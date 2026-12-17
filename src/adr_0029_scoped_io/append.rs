use super::*;
use crate::adr_0030_generic_scopes::Policy;
use crate::adr_0031_grant_identity::{FileScope, Parameter, Role};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    OpenRead,
    Read,
    Open,
    Append,
    Sync,
    Close,
}

impl Operation {
    pub fn name(self) -> &'static str {
        match self {
            Self::OpenRead => "FsOpenRead",
            Self::Read => "FsRead",
            Self::Open => "FsOpenAppend",
            Self::Append => "FsAppend",
            Self::Sync => "FsSync",
            Self::Close => "FsClose",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::OpenRead,
            Self::Read,
            Self::Open,
            Self::Append,
            Self::Sync,
            Self::Close,
        ]
        .into_iter()
        .find(|op| op.name() == name)
    }
}

pub trait Directory {
    fn open_read(&self, _path: &[u8]) -> Option<&dyn File> {
        None
    }
    fn open_append(&self, path: &[u8]) -> Option<&dyn File>;
}

pub trait File {
    fn read(&self, _into: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::PermissionDenied.into())
    }
    fn read_at(&self, _offset: i64, _into: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::PermissionDenied.into())
    }
    fn append(&self, bytes: &[u8]) -> std::io::Result<()>;
    fn append_some(&self, bytes: &[u8]) -> std::io::Result<usize> {
        self.append(bytes).map(|()| bytes.len())
    }
    fn sync(&self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn close(&self) -> std::io::Result<()>;
}

#[cfg(test)]
thread_local! {
    pub static SCANS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

pub fn matches(pattern: &[u8], path: &[u8]) -> bool {
    #[cfg(test)]
    {
        let (parts, paths) = SCANS.get();
        SCANS.set(if pattern == b"*" {
            (parts + 1, paths)
        } else {
            (parts, paths + 1)
        });
    }
    fn split(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
        let at = bytes.iter().position(|&b| b == b'/')?;
        Some((&bytes[..at], &bytes[at + 1..]))
    }
    fn component(rule: &[u8], name: &[u8]) -> bool {
        if matches!(name.first(), None | Some(b'.')) || name.contains(&0) || name.contains(&b'/') {
            return false;
        }
        let Some(star) = rule.iter().position(|&b| b == b'*') else {
            return rule == name;
        };
        let suffix = &rule[star + 1..];
        name.len() >= rule.len()
            && !suffix.contains(&b'*')
            && name.starts_with(&rule[..star])
            && name.ends_with(suffix)
    }
    if pattern == b"**" {
        return !path.contains(&0)
            && path
                .split(|&b| b == b'/')
                .all(|part| !matches!(part, b"" | b"." | b".."));
    }
    if !pattern.contains(&b'/') {
        return component(pattern, path);
    }
    matches!((split(pattern), split(path)), (Some((dir,file)),Some((a,b))) if component(dir,a) && component(file,b))
}

// The host chooses the file and keeps the close obligation. The guest
// receives only the operation that appends the requested bytes.
pub type Append<'a> = dyn Fn(&[u8]) -> std::io::Result<()> + 'a;

pub fn denied(_: &[u8]) -> std::io::Result<()> {
    Err(std::io::ErrorKind::PermissionDenied.into())
}

pub fn value_type(
    defs: &Definitions,
    ty: &TypeName,
    brands: &[String],
    parameters: &[Parameter],
) -> Result<crate::data::Ty> {
    use crate::data::{Errors, ResultShape, Ty};
    match (ty.name.as_str(), ty.args.as_slice()) {
        ("AppendFile" | "ReadFile", _) => Ok(Ty::OwnedFile(policy(defs, ty, parameters)?)),
        ("Result", [value, error])
            if ty.bound.is_none()
                && (matches!(value.name.as_str(), "AppendFile" | "ReadFile")
                    || defs
                        .aliases
                        .record(&value.name)
                        .is_some_and(|r| r.has_files())) =>
        {
            let resolve = |t: &TypeName| value_type(defs, t, brands, parameters);
            let success = resolve(value)?;
            let Some(shape @ (ResultShape::Record(_) | ResultShape::File(_))) =
                ResultShape::from_value(success)
            else {
                return Err(Error::new(
                    value.span.clone(),
                    "expected a file owner without borrowed views",
                ));
            };
            let owner = crate::adr_0018_finish::Owner {
                success,
                resolve: &resolve,
            };
            Ok(Ty::Result(
                shape,
                Errors::parse_in(error, &defs.aliases, Some(&owner))?,
            ))
        }
        (name, [_, ..])
            if let Some(mut r) = defs.aliases.record(name)
                && let Some(declared) = r.files[0] =>
        {
            let (arity, description) = if r.files[1].is_some() {
                (4, "two policy and grant pairs")
            } else if declared.grant.is_some() {
                (2, "a policy and a grant")
            } else {
                (1, "one policy")
            };
            if ty.args.len() != arity {
                return Err(Error::new(
                    ty.span.clone(),
                    format!("{name} expects {description}"),
                ));
            }
            for (slot, args) in r.files.iter_mut().zip(ty.args.chunks(2)) {
                *slot = Some(policy_arguments(defs, ty, args, parameters)?);
            }
            match &ty.bound {
                Some(crate::syntax::Bound::Fields(selection, names)) => {
                    let selected = defs.aliases.records.select(r, *selection, names)?;
                    if !selected.has_files() {
                        return Err(Error::new(
                            ty.span.clone(),
                            "this selection has no file, omit the policy argument",
                        ));
                    }
                    Ok(Ty::Record(selected))
                }
                None => Ok(Ty::Record(r)),
                _ => Err(Error::new(
                    ty.span.clone(),
                    "unexpected refinement on a file owner",
                )),
            }
        }
        _ => defs.aliases.result_type(ty, brands),
    }
}

pub fn policy(defs: &Definitions, ty: &TypeName, parameters: &[Parameter]) -> Result<FileScope> {
    if ty.bound.is_some() {
        return Err(Error::new(ty.span.clone(), "expected a named PathPolicy"));
    }
    policy_arguments(defs, ty, &ty.args, parameters)
}

fn policy_arguments(
    defs: &Definitions,
    ty: &TypeName,
    args: &[TypeName],
    parameters: &[Parameter],
) -> Result<FileScope> {
    let (arg, grant) = match args {
        [arg] => (arg, None),
        [arg, g] => {
            let Some(i) = parameters.iter().position(|p| {
                p.name == g.name && p.role == Role::Grant && g.args.is_empty() && g.bound.is_none()
            }) else {
                return Err(Error::new(
                    g.span.clone(),
                    format!("expected a declared grant identity, found `{}`", g.name),
                ));
            };
            (arg, Some(i))
        }
        _ => {
            return Err(Error::new(
                ty.span.clone(),
                "expected one PathPolicy argument and an optional grant identity",
            ));
        }
    };
    if !arg.args.is_empty() || arg.bound.is_some() {
        return Err(Error::new(ty.span.clone(), "expected a named PathPolicy"));
    }
    let policy = if let Some(i) = parameters.iter().position(|p| p.name == arg.name) {
        if parameters[i].role != Role::Policy {
            return Err(Error::new(
                arg.span.clone(),
                "a grant identity cannot serve as a file policy",
            ));
        }
        Policy::Parameter(i)
    } else {
        let record = defs
            .constants
            .concrete(&defs.aliases, "PathPolicy", &arg.name, &arg.span)?;
        defs.constants.get(record, "pattern", &arg.span)?;
        Policy::Named(record.id)
    };
    Ok(FileScope {
        policy,
        grant,
        read_only: matches!(
            ty.name.as_str(),
            "ReadFile" | "&mut ReadFile" | "&ReadDir" | "FsOpenRead" | "FsRead"
        ),
    })
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::{
        cell::Cell,
        fs,
        io::{self, Write},
    };

    const SOURCE: &str = include_str!("../../tests/programs/append-handle.alu");

    #[test]
    fn scoped_io_appends_raw_bytes_and_returns_the_file_to_the_host_on_each_exit() {
        let program = compile(SOURCE).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("today.log");
        for (fail, status, calls, expected) in [
            (0, 0, 2, b"old\xffhit\x00\xff!".as_slice()),
            (1, 2, 1, b"old!"),
            (2, 2, 2, b"old\xffhit!"),
        ] {
            fs::write(&path, b"old").unwrap();
            let file = fs::OpenOptions::new().append(true).open(&path).unwrap();
            let count = Cell::new(0);
            let append = |bytes: &[u8]| {
                count.set(count.get() + 1);
                if fail == count.get() {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                (&file).write_all(bytes)
            };
            let result = program.command_with_grants(
                &[b"test", b"\xffhit"],
                &mut io::empty(),
                &mut io::sink(),
                &mut io::sink(),
                &mut System,
                crate::effects::Grants {
                    writers: &[&append],
                    ..Default::default()
                },
            );
            assert_eq!(result.unwrap().unwrap(), status);
            assert_eq!(count.get(), calls);
            (&file).write_all(b"!").unwrap();
            assert_eq!(fs::read(&path).unwrap(), expected);
        }
        let status = program.command(
            &[b"test", b"no host"],
            &mut io::empty(),
            &mut io::sink(),
            &mut io::sink(),
            &mut System,
        );
        assert_eq!(status, Some(2));
    }

    #[test]
    fn scoped_io_requires_both_the_policy_and_an_exclusive_handle() {
        for (source, reason) in [
            (include_str!("../../tests/programs/append-handle-policy.alu").to_owned(), "LogOutput.write requires FsAppend<Logs>"),
            (SOURCE.replace("log: &mut AppendFile<Logs>", "log: &mut AppendFile<Audit>"), "expected &mut AppendFile<Logs>, found &mut AppendFile<Audit>"),
            (SOURCE.replace("needs FsAppend<Logs>", "needs FsAppend<Audit>"),"appendHit requires FsAppend<Logs>"),
            (SOURCE.replace("needs LogWriter {","{"),"AppendFile.append requires FsAppend<Logs>"),
            (SOURCE.replace("file.append(data)", "file.truncate()"),"permits only append"),
            (SOURCE.replace("file.append(data)", "file.openAppend(data)"),"permits only append"),
            (SOURCE.replace("file.append(data)", "let x = file; file.append(data)"), "cannot copy an append handle"),
            (SOURCE.replace("handle report(argv[1])","handle appendHit(log, argv[1])"), "already mutably borrowed"),
            (SOURCE.replace("type App = Logs;", "struct Other { value: usize } type App = Other;"), "does not implement PathPolicy"),
            (SOURCE.replace("effect Output", "effect FsAppend { fn fake() -> Unit; } effect Output"), "reserved name"),
            (SOURCE.replace("file.append(data)", "file.append(stale)").replace("    file.append(stale)", "    let mut buf = [0u8; 1]; let stale = &buf[0..1]; buf[0] = b'x'; file.append(stale)"), "invalidate borrowed bytes"),
        ] {
            let error = compile(&source).err().unwrap_or_else(|| panic!("accepted {source}"));
            assert!(error.message.contains(reason), "expected {reason}: {error:?}");
        }
    }
}
