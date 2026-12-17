use crate::adr_0031_grant_identity::{self as grants, FileScope, Parameter, Role};
use crate::{
    aliases::Aliases,
    data::{ResultShape, Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
};

// Generic scopes are local to a signature. A concrete scope is the
// declaration identity, even when two patterns have identical bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Policy {
    Named(usize),
    Parameter(usize),
}

impl Policy {
    pub fn name(self, aliases: &Aliases, parameters: &[Parameter]) -> String {
        match self {
            Self::Named(r) => aliases.records.name(r),
            Self::Parameter(i) => parameters
                .get(i)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("policy parameter {}", i + 1)),
        }
    }

    pub fn accepts(self, actual: Self) -> bool {
        matches!(self, Self::Parameter(_)) || self == actual
    }
}

impl Ty {
    pub fn file_policy(self) -> Option<FileScope> {
        match self {
            Self::AppendDir(p)
            | Self::OwnedFile(p)
            | Self::AppendFile(p)
            | Self::Result(ResultShape::File(p), _) => Some(p),
            _ => None,
        }
    }

    pub fn file_scopes(self) -> impl Iterator<Item = FileScope> {
        match self {
            Self::Record(r) | Self::Result(ResultShape::Record(r), _) => r.files,
            _ => [self.file_policy(), None],
        }
        .into_iter()
        .flatten()
    }

    pub fn substitute_file(self, lookup: impl Fn(usize) -> FileScope) -> Self {
        self.map_file(|scope| scope.substitute(&lookup))
    }

    pub fn map_file(mut self, update: impl Fn(FileScope) -> FileScope) -> Self {
        match &mut self {
            Self::AppendDir(p)
            | Self::OwnedFile(p)
            | Self::AppendFile(p)
            | Self::Result(ResultShape::File(p), _) => *p = update(*p),
            Self::Record(r) | Self::Result(ResultShape::Record(r), _) => {
                for p in r.files.iter_mut().flatten() {
                    *p = update(*p);
                }
            }
            _ => {}
        }
        self
    }
}

// Each call binds the callee's parameters to policies in the caller's
// scope. Substitute the result as well as each permission.
pub fn instantiate(
    aliases: &Aliases,
    caller: &[Parameter],
    callee: &Signature,
    args: &[(Ty, &Span)],
    effects: &mut [Effect],
    result: Ty,
) -> Result<Ty> {
    if callee.file_parameters.is_empty() {
        return Ok(result);
    }
    let mut bindings: Vec<Option<(FileScope, Span)>> = vec![None; callee.file_parameters.len()];
    for ((_, ty), &(actual, span)) in callee.captures.iter().chain(&callee.params).zip(args) {
        for (formal, got) in ty.file_scopes().zip(actual.file_scopes()) {
            for i in formal.slots() {
                let param = &callee.file_parameters[i];
                if param.role == Role::Grant {
                    grants::check_grant(caller, got, bindings[i].as_ref(), span, &callee.name)?;
                } else if let Some((want, first)) = &bindings[i]
                    && want.policy != got.policy
                {
                    let name = |p: FileScope| p.policy.name(aliases, caller);
                    return Err(Error::new(
                        span.clone(),
                        format!(
                            "file policy mismatch in {}: expected {}, found {}",
                            callee.name,
                            name(*want),
                            name(got)
                        ),
                    )
                    .related(
                        first.clone(),
                        format!("this file sets {} to {}", param.name, name(*want)),
                    ));
                }
                bindings[i].get_or_insert((got, span.clone()));
            }
        }
    }
    let lookup = |i: usize| bindings[i].as_ref().expect("scope has a file input").0;
    for effect in effects {
        if let Effect::File(_, scope) = effect {
            *scope = scope.substitute(lookup);
        }
    }
    Ok(result.substitute_file(lookup))
}

pub fn file(ty: Ty, index: usize) -> FileScope {
    ty.file_scopes().nth(index).expect("checked file input")
}

// Resolve both sides of a named callback in the caller's scope. A repeated
// parameter uses its first file as the source, then matches_operation checks
// every occurrence against the corresponding expected type.
pub fn callback<'a>(
    sig: &'a Signature,
    lookup: impl Fn(usize) -> FileScope,
) -> std::borrow::Cow<'a, Signature> {
    if sig.file_parameters.is_empty() {
        return std::borrow::Cow::Borrowed(sig);
    }
    let mut resolved = sig.clone();
    for (_, ty) in &mut resolved.params {
        *ty = ty.substitute_file(&lookup);
    }
    resolved.result = resolved.result.substitute_file(&lookup);
    for effect in &mut resolved.needs {
        if let Effect::File(_, scope) = effect {
            *scope = scope.substitute(&lookup);
        }
    }
    std::borrow::Cow::Owned(resolved)
}

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::{cell::RefCell, io};

    const SOURCE: &str = include_str!("../tests/programs/append-scopes.alu");
    const MIXED: &str = include_str!("../tests/programs/append-scopes-mixed.alu");

    #[test]
    fn generic_scopes_preserve_each_writer_and_stop_on_failure() {
        let program = compile(SOURCE).unwrap();
        for fail in [0, 1, 2] {
            let calls = RefCell::new(Vec::new());
            let record = |id, bytes: &[u8]| {
                calls.borrow_mut().push((id, bytes.to_owned()));
                if fail == id {
                    Err(io::ErrorKind::StorageFull.into())
                } else {
                    Ok(())
                }
            };
            let status = program
                .command_with_grants(
                    &[b"test", b"data"],
                    &mut io::empty(),
                    &mut io::sink(),
                    &mut io::sink(),
                    &mut System,
                    crate::effects::Grants {
                        writers: &[&|b| record(1, b), &|b| record(2, b)],
                        ..Default::default()
                    },
                )
                .unwrap()
                .unwrap();
            assert_eq!(status, if fail == 0 { 0 } else { 2 });
            let expected = [(1, b"data".to_vec()), (2, b"saved".to_vec())];
            assert_eq!(
                calls.into_inner(),
                &expected[..if fail == 1 { 1 } else { 2 }]
            );
        }
    }

    #[test]
    fn generic_scopes_require_every_substituted_permission_and_match_repeated_inputs() {
        for first in ["Logs", "Audit"] {
            for second in ["Logs", "Audit"] {
                for permissions in [
                    "",
                    " needs FsAppend<Logs>",
                    " needs FsAppend<Audit>",
                    " needs FsAppend<Logs>, FsAppend<Audit>",
                ] {
                    for (template, same) in [(SOURCE, false), (MIXED, true)] {
                        let src = template
                            .replace(
                                "log: &mut AppendFile<Logs>",
                                &format!("log: &mut AppendFile<{first}>"),
                            )
                            .replace(
                                "audit: &mut AppendFile<Audit>",
                                &format!("audit: &mut AppendFile<{second}>"),
                            )
                            .replace(" needs FsAppend<Logs>, FsAppend<Audit>", permissions);
                        let err = compile(&src).err();
                        if same && first != second {
                            let error = err.unwrap();
                            assert!(error.message.contains("file policy mismatch"), "{error:?}");
                            assert_eq!(&src[error.span.clone()], "audit");
                            assert_eq!(&src[error.labels()[0].0.clone()], "log");
                        } else if let Some(policy) = [first, second]
                            .into_iter()
                            .find(|p| !permissions.contains(p))
                        {
                            let error = err.unwrap();
                            assert_eq!(error.message, format!("send requires FsAppend<{policy}>"));
                        } else {
                            assert!(err.is_none(), "{src} {err:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn generic_scopes_check_the_abstract_body_before_any_call() {
        for (src, reason) in [
            (
                SOURCE.replace("send(log, audit,", "send(log, log,"),
                "already borrowed",
            ),
            (
                SOURCE.replace("needs Writers<A, B>", "needs FsAppend<A>"),
                "reportTo requires FsAppend<B>",
            ),
            (
                SOURCE.replace("needs AppendSession<T>", "needs FsAppend<Logs>"),
                "appendHit requires FsAppend<T>",
            ),
            (
                SOURCE.replace("needs FsAppend<P>", "needs FsAppend<Audit>"),
                "LogOutput.write requires FsAppend<P>",
            ),
            (
                SOURCE
                    .replace(
                        "appendHit<S>(file: &mut AppendFile<S>",
                        "appendHit(file: &mut AppendFile<Logs>",
                    )
                    .replace("needs FsAppend<S>", "needs FsAppend<Logs>"),
                "expected AppendFile<Logs>",
            ),
            (
                SOURCE
                    .replace("fn main(", "fn main<L>(")
                    .replace("log: &mut AppendFile<Logs>", "log: &mut AppendFile<L>"),
                "concrete file policy",
            ),
        ] {
            let err = compile(&src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(err.message.contains(reason), "expected {reason}: {err:?}");
        }
    }
}

#[cfg(test)]
mod callbacks {
    use crate::{allocation::System, compiler::compile};
    use std::{cell::RefCell, io};
    const SOURCE: &str = include_str!("../tests/programs/callback-files.alu");

    #[test]
    fn callback_files_preserve_authority_at_invocation_and_forwarding() {
        let swapped = include_str!("../tests/programs/callback-files-swapped.alu");
        for (src, reason) in [
            (swapped.to_owned(), "file policy mismatch forwarding store"),
            (
                SOURCE.replace("writer(first, second,", "writer(second, first,"),
                "file policy mismatch in writer",
            ),
            (
                SOURCE.replace("needs FsAppend<Logs>", "needs FsAppend<Audit>"),
                "publish requires FsAppend<Logs>",
            ),
            (
                SOURCE.replace("relay(log, audit,", "relay(audit, log,"),
                "publish requires FsAppend<Audit>",
            ),
            (
                SOURCE.replace("dest.append(data)", "other.append(data)"),
                "AppendFile.append requires FsAppend<Y>",
            ),
            (
                SOURCE
                    .replace("publish<Y, X>", "publish<X>")
                    .replace("other: &mut AppendFile<Y>", "other: &mut AppendFile<X>"),
                "does not match",
            ),
            (
                SOURCE.replace("writer(first, second,", "writer(first, first,"),
                "already borrowed",
            ),
        ] {
            let error = compile(&src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(
                error.message.contains(reason),
                "expected {reason}: {error:?}"
            );
        }
    }

    #[test]
    fn callback_files_charge_the_selected_policy_independent_of_parameter_order() {
        for (receiver, policy) in [("dest", "X"), ("other", "Y")] {
            for order in ["X, Y", "Y, X"] {
                for (files, first, second) in [
                    ("log, audit", "Logs", "Audit"),
                    ("audit, log", "Audit", "Logs"),
                ] {
                    for permission in ["Logs", "Audit"] {
                        let needed = if policy == "X" { first } else { second };
                        let src = SOURCE
                            .replace("publish<Y, X>", &format!("publish<{order}>"))
                            .replace("dest.append(data)", &format!("{receiver}.append(data)"))
                            .replace("needs FsAppend<X>", &format!("needs FsAppend<{policy}>"))
                            .replace("relay(log, audit,", &format!("relay({files},"))
                            .replace(
                                "needs FsAppend<Logs>",
                                &format!("needs FsAppend<{permission}>"),
                            );
                        if permission != needed {
                            let err = compile(&src).err().unwrap();
                            assert_eq!(err.message, format!("publish requires FsAppend<{needed}>"));
                            continue;
                        }
                        let program = compile(&src).unwrap();
                        let calls = RefCell::new(Vec::new());
                        let record = |id, bytes: &[u8]| {
                            calls.borrow_mut().push((id, bytes.to_owned()));
                            Ok(())
                        };
                        let status = program
                            .command_with_grants(
                                &[b"test"],
                                &mut io::empty(),
                                &mut io::sink(),
                                &mut io::sink(),
                                &mut System,
                                crate::effects::Grants {
                                    writers: &[&|b| record("Logs", b), &|b| record("Audit", b)],
                                    ..Default::default()
                                },
                            )
                            .unwrap()
                            .unwrap();
                        assert_eq!(status, 0);
                        assert_eq!(calls.into_inner(), [(needed, b"event".to_vec())]);
                    }
                }
            }
        }
    }
}
