use crate::{
    adr_0030_generic_scopes::Policy,
    aliases::Aliases,
    data::Span,
    diagnostic::{Error, Result},
    syntax::TypeName,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Policy,
    Grant,
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub name: String,
    pub role: Role,
    pub binding: Option<Span>,
}

pub fn arguments<'a>(aliases: &Aliases, ty: &'a TypeName) -> &'a [TypeName] {
    let source = match (ty.name.as_str(), ty.args.as_slice()) {
        ("Result", [value, _]) => value,
        _ => ty,
    };
    match source.name.as_str() {
        "AppendFile" | "&mut AppendFile" | "&AppendDir" | "ReadFile" | "&mut ReadFile"
        | "&ReadDir" => &source.args,
        name if aliases.record(name).is_some_and(|r| r.has_files()) => &source.args,
        _ => &[],
    }
}

pub fn partition<'a>(
    aliases: &Aliases,
    generics: Vec<String>,
    inputs: impl Iterator<Item = &'a TypeName> + Clone,
) -> (Vec<Parameter>, Vec<String>) {
    let mut files = vec![];
    let mut allocators = vec![];
    for name in generics {
        let role = inputs.clone().find_map(|ty| {
            arguments(aliases, ty)
                .iter()
                .position(|arg| arg.name == name)
        });
        if let Some(position) = role {
            files.push(Parameter {
                name,
                role: if position % 2 == 0 {
                    Role::Policy
                } else {
                    Role::Grant
                },
                binding: None,
            });
        } else {
            allocators.push(name);
        }
    }
    (files, allocators)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileScope {
    pub read_only: bool,
    pub policy: Policy,
    pub grant: Option<usize>,
}

impl FileScope {
    // Only field declarations use consecutive policy and grant pairs.
    // Functions can declare their parameters in any order.
    pub fn record_slot(self) -> usize {
        let Policy::Parameter(i) = self.policy else {
            unreachable!("file fields require a policy parameter")
        };
        i / 2
    }

    pub fn name(self, aliases: &Aliases, params: &[Parameter]) -> String {
        let mut name = self.policy.name(aliases, params);
        if let Some(i) = self.grant {
            name.push_str(", ");
            name.push_str(&grant_name(params, i));
        }
        name
    }

    pub fn accepts_policy(self, actual: Self) -> bool {
        self.read_only == actual.read_only && self.policy.accepts(actual.policy)
    }

    pub fn substitute(self, lookup: impl Fn(usize) -> Self) -> Self {
        Self {
            read_only: self.read_only,
            policy: match self.policy {
                Policy::Named(_) => self.policy,
                Policy::Parameter(i) => lookup(i).policy,
            },
            grant: self.grant.and_then(|i| lookup(i).grant),
        }
    }

    pub fn slots(self) -> impl Iterator<Item = usize> {
        let policy = match self.policy {
            Policy::Named(_) => None,
            Policy::Parameter(i) => Some(i),
        };
        policy.into_iter().chain(self.grant)
    }

    pub fn same(self, other: Self, role: Role) -> bool {
        match role {
            Role::Policy => self.policy == other.policy,
            Role::Grant => self.grant == other.grant,
        }
    }
}

fn grant_name(params: &[Parameter], i: usize) -> String {
    params
        .get(i)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| format!("grant {}", i + 1))
}

pub fn check_grant(
    params: &[Parameter],
    actual: FileScope,
    previous: Option<&(FileScope, Span)>,
    site: &Span,
    callee: &str,
) -> Result<()> {
    let Some(got) = actual.grant else {
        return Err(Error::new(
            site.clone(),
            format!(
                "{callee} requires a known grant, bind the directory with `with grant` before opening the file"
            ),
        ));
    };
    if let Some((first, span)) = previous
        && let Some(want) = first.grant
        && got != want
    {
        let mut error = Error::new(
            site.clone(),
            format!(
                "grant mismatch in {callee}: expected {}, found {}",
                grant_name(params, want),
                grant_name(params, got)
            ),
        )
        .related(span.clone(), "first argument fixes the grant here");
        for i in [want, got] {
            if let Some(binding) = &params[i].binding {
                error = error.related(
                    binding.clone(),
                    format!("grant {} introduced here", params[i].name),
                );
            }
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/support/grants.rs"]
mod grants;

#[cfg(test)]
mod tests {
    use super::grants;
    use crate::{
        adr_0029_scoped_io::append::{Directory, File},
        allocation::System,
        compiler::compile,
        effects::Grants,
    };
    use std::{cell::RefCell, io};

    const PAIR: &str = include_str!("../tests/programs/grant-pair.alu");
    const ESCAPE: &str = include_str!("../tests/programs/grant-escape.alu");
    const HANDLER: &str = include_str!("../tests/programs/grant-handler.alu");
    struct Log<'a> {
        events: &'a RefCell<String>,
        fail: &'a str,
        write: char,
        close: char,
    }
    impl File for Log<'_> {
        fn append(&self, data: &[u8]) -> io::Result<()> {
            assert_eq!(data, b"event");
            self.events.borrow_mut().push(self.write);
            if self.fail.contains(self.write) {
                return Err(io::ErrorKind::StorageFull.into());
            }
            Ok(())
        }
        fn close(&self) -> io::Result<()> {
            self.events.borrow_mut().push(self.close);
            if self.fail.contains(self.close) {
                return Err(io::ErrorKind::Other.into());
            }
            Ok(())
        }
    }
    impl Directory for Log<'_> {
        fn open_append(&self, path: &[u8]) -> Option<&dyn File> {
            assert_eq!(path, b"api/hits.log");
            let id = if self.write == 'A' { '1' } else { '2' };
            self.events.borrow_mut().push(id);
            (!self.fail.contains(id)).then_some(self)
        }
    }

    struct Logs<'a>(Log<'a>, Log<'a>);
    impl Directory for Logs<'_> {
        fn open_append(&self, path: &[u8]) -> Option<&dyn File> {
            let (id, log) = match path {
                b"api/hits.log" | b"api/today.log" => ('1', &self.0),
                b"api/errors.log" => ('2', &self.1),
                _ => panic!("unexpected path {path:?}"),
            };
            log.events.borrow_mut().push(id);
            if log.fail.contains(id) {
                None
            } else {
                Some(log)
            }
        }
    }

    #[test]
    fn ownership_model_grant_identity_closes_every_successful_open() {
        for grants::Case {
            source: src,
            outcomes: cases,
        } in grants::cases()
        {
            let program = compile(src).unwrap();
            for (fail, expected, trace) in cases {
                let events = RefCell::default();
                let file = |write, close| Log {
                    events: &events,
                    fail: &fail,
                    write,
                    close,
                };
                let logs = Logs(file('A', 'a'), file('B', 'b'));
                let separate: [&dyn Directory; 2] = [&logs.0, &logs.1];
                let shared: [&dyn Directory; 1] = [&logs];
                let got = program.command_with_grants(
                    &[b"test", b"event"],
                    &mut io::empty(),
                    &mut io::sink(),
                    &mut io::sink(),
                    &mut System,
                    Grants {
                        directories: if src == grants::RECORD_GRANTS {
                            &separate
                        } else {
                            &shared
                        },
                        ..Default::default()
                    },
                );
                assert_eq!(got.unwrap().unwrap(), expected);
                assert_eq!(events.into_inner(), trace);
            }
        }
    }

    #[test]
    fn record_grants_check_each_owner_and_effect() {
        let src = grants::RECORD_GRANTS;
        for (from, to, reason) in [
            (
                "pack(move hits, move copyLog)",
                "pack(move copyLog, move hits)",
                "found Pair<Logs, B, Logs, A>",
            ),
            (
                "Pair<P, X, Q, Y>",
                "Pair<P, Y, Q, X>",
                "found Pair<P, X, Q, Y>",
            ),
            (
                "Pair<P, X, Q, Y>",
                "Pair<P, X, Y, Q>",
                "expected a declared grant identity",
            ),
            (
                "second: AppendFile<T, H>",
                "second: AppendFile<S, G>",
                "each struct grant",
            ),
            (
                "Pair<S, G, T, H>, data",
                "Pair<S, G, T, H> without { first }, data",
                "no parameter supplies file identity `S`",
            ),
            ("FsAppend<T, H>, ", "", "send requires FsAppend<T, H>"),
            (
                "FsClose<T, H>",
                "FsClose<T, G>",
                "send requires FsClose<T, H>",
            ),
            (
                "let initial = send(move first, data);",
                "let initial: Int = 0;",
                "without AppendFile.close",
            ),
            (
                "let last = send(move second, data);",
                "let last: Int = 0;",
                "without AppendFile.close",
            ),
            (
                "deliver(move files, argv[1])",
                "move files",
                "grant `B` cannot leave this scope",
            ),
            (
                "deliver(move files, argv[1])",
                "0",
                "end of grant scope requires AppendFile.close",
            ),
        ] {
            let code = src.replace(from, to);
            let error = compile(&code)
                .err()
                .unwrap_or_else(|| panic!("accepted {to}"));
            assert!(error.message.contains(reason), "{to}: {error:?}");
        }
        let same = src.replace("fn main(", "fn same<S, G>(files: Pair<S, G, S, G>) -> Pair<S, G, S, G> { move files } fn main(")
            .replace("deliver(move files,", "deliver(same(move files),");
        let err = compile(&same).err().unwrap();
        assert_eq!(err.message, "grant mismatch in same: expected A, found B");
    }

    #[test]
    fn record_grants_preserve_the_second_grant_in_remainders_and_callbacks() {
        let code = grants::RECORD_GRANTS
            .replace(
                "fn main(",
                "
        fn keepSecond<S, G, T, H>(files: Pair<S, G, T, H>) -> Pair<S, G, T, H> without { first }
            needs FsClose<S, G> {
            let { first, ..rest } = move files;
            discard AppendFile.close(move first);
            move rest
        }
        fn forward<S, G, T, H, E: NoRaise>(files: Pair<S, G, T, H>, data: Bytes,
            save: fn(Pair<S, G, T, H>, Bytes) -> Int needs E) -> Int needs E {
            save(move files, data)
        }
        fn main(",
            )
            .replace(
                "deliver(move files, argv[1])",
                "forward(move files, argv[1], deliver)",
            );
        compile(&code).unwrap();
        for (from, to, reason) in [
            ("T, H> without", "T, G> without", "found Pair without"),
            (
                "save: fn(Pair<S, G, T, H>",
                "save: fn(Pair<S, H, T, G>",
                "file policy mismatch in save",
            ),
        ] {
            let err = compile(&code.replace(from, to)).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn ownership_model_grant_transfers_consume_even_on_close_failure() {
        let source = include_str!("../tests/programs/grant-transfer.alu");
        for (arm, status) in [
            ("Ok(_)", 0),
            ("Err(Combined.Work(_))", 2),
            ("Err(Combined.Cleanup(_, _))", 3),
            ("Err(Combined.Both(_, _))", 4),
        ] {
            let bad = source.replace(
                &format!("{arm} => {status},"),
                &format!("{arm} => -> Int {{ discard AppendFile.close(move file); {status} }},"),
            );
            let err = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(err.message.contains("closed or moved file"), "{err:?}");
            assert!(err.span.start > bad.find("match finish").unwrap());
        }
        for (before, after, reason) in [
            (
                "let { first }",
                "discard AppendFile.close(move second); let { first }",
                "closed or moved file",
            ),
            (
                "let initial = send(move first, data);",
                "let initial: Int = 0;",
                "without AppendFile.close",
            ),
            (
                "let { first } = move rest;",
                "let { first, ..rest2 } = move files;",
                "moved struct",
            ),
            (
                "deliver(move files,",
                "discard AppendFile.close(move hits); deliver(move files,",
                "closed or moved file",
            ),
        ] {
            let bad = source.replace(before, after);
            let err = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(err.message.contains(reason), "{err:?}");
        }
        let escape = source
            .replace("with grant(logs)", "let files = with grant(logs)")
            .replace("let files = Pair", "Pair")
            .replace(
                "move errors };\n        deliver(move files, argv[1])\n    }",
                "move errors }\n    };\n    deliver(move files, argv[1])",
            );
        let err = compile(&escape).err().expect("pair escaped its grant");
        assert!(
            err.message.contains("grant `G` cannot leave this scope"),
            "{err:?}"
        );
        assert_eq!(
            &escape[err.span],
            "Pair { first: move hits, second: move errors }"
        );
    }

    #[test]
    fn grant_identity_requires_one_binding_and_rejects_erasure_on_return() {
        let mixed = include_str!("../tests/programs/grant-mixed.alu");
        let err = compile(mixed).err().unwrap();
        assert_eq!(
            err.message,
            "grant mismatch in closeIn: expected B, found A"
        );
        assert_eq!(&mixed[err.span.clone()], "move file");
        assert_eq!(
            err.labels()
                .iter()
                .map(|(s, _)| &mixed[s.clone()])
                .collect::<Vec<_>>(),
            ["second", "B", "A"]
        );
        compile(&mixed.replace("closeIn(second,", "closeIn(first,")).unwrap();
        let other = PAIR
            .replace(
                "let status: Int = match dir.",
                "let status: Int = with grant(logs) as other<B> { match other.",
            )
            .replace("                };", "                } };");
        let lost = ESCAPE
            .replace(
                "fn open(logs",
                r#"
            fn raw(logs: &AppendDir<Logs>) -> Result<AppendFile<Logs>, OpenError>
                needs FsOpenAppend<Logs> { logs.openAppend(b"api/x.log") }
            fn open(logs"#,
            )
            .replace(r#"dir.openAppend(b"api/hits.log")"#, "raw(dir)");
        for (src, reason) in [
            (other, "grant mismatch in appendPair: expected A, found B"),
            (ESCAPE.into(), "grant `G` cannot leave this scope"),
            (lost, "could return a file without its grant"),
            (
                ESCAPE
                    .replace("        dir.openAppend", "        return dir.openAppend")
                    .replace("log\")", "log\");"),
                "found Result<AppendFile<Logs, G>",
            ),
            (
                PAIR.replace("openLog(dir,", "openLog(logs,"),
                "requires a known grant",
            ),
            (
                PAIR.replace("as dir<A>", "as dir<Logs>"),
                "choose a fresh grant",
            ),
            (
                PAIR.replace("grant(logs)", "grant(argv)"),
                "requires an AppendDir",
            ),
            (
                PAIR.replace("WriteTo<S, G> {", "WriteTo<S, S> {"),
                "declared grant identity",
            ),
            (
                PAIR.replace(
                    "let closed = AppendFile.close(move second);",
                    "let closed = fileClose();",
                )
                .replace(
                    "fn main(",
                    "fn fileClose() -> Result<Unit, CloseError> { Ok(()) } fn main(",
                ),
                "end of grant scope requires AppendFile.close",
            ),
            (
                mixed.replace("closeIn(second, move file)?;", ""),
                "end of grant scope requires AppendFile.close",
            ),
        ] {
            let err = compile(&src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(
                err.message.contains(reason),
                "expected {reason}, got {err:?}\n{src}"
            );
        }
    }

    #[test]
    fn grant_identity_checks_effects_on_captures_helpers_and_callbacks() {
        let reversed = PAIR
            .replace("needs WriteTo<S, G>", "needs Reversed<G, S>")
            .replace(
                "effects LogWriter",
                "effects Reversed<G, S> = WriteTo<S, G>; effects LogWriter",
            );
        compile(&reversed).unwrap();
        let missing = PAIR.replace(", FsClose<Logs>", "");
        assert_eq!(
            compile(&missing).err().unwrap().message,
            "AppendFile.close requires FsClose<Logs>"
        );
        let extra = include_str!("../tests/programs/grant-handler-extra.alu");
        assert_eq!(
            compile(extra).err().unwrap().message,
            "Mirror.write requires FsAppend<S, H>"
        );
        for permissions in ["FsAppend<S, G>, FsAppend<S, H>", "FsAppend<S>"] {
            compile(&extra.replace("needs FsAppend<S, G> {", &format!("needs {permissions} {{")))
                .unwrap();
        }
        let wide = HANDLER
            .replace(
                "Logger<G, S>(file: &mut AppendFile<S, G>)",
                "Logger<S>(file: &mut AppendFile<S>)",
            )
            .replacen("needs FsAppend<S, G>", "needs FsAppend<S>", 1);
        assert_eq!(
            compile(&wide).err().unwrap().message,
            "Logger.write requires FsAppend<S>"
        );
        let wrong = HANDLER.replace("fn(&mut AppendFile<P, G>", "fn(&mut AppendFile<P, P>");
        assert!(compile(&wrong).is_err());
    }
}
