use crate::{
    adr_0035_library_policies::Record,
    aliases::Aliases,
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
    syntax::TypeName,
};

// Generic scopes are local to a signature. A concrete scope is the
// declaration identity, even when two patterns have identical bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Named(Record),
    Parameter(usize),
}

impl Policy {
    pub fn name(self, aliases: &Aliases, parameters: &[String]) -> String {
        match self {
            Self::Named(r) => aliases.records.get(r).name.clone(),
            Self::Parameter(i) => parameters
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("policy parameter {}", i + 1)),
        }
    }

    pub fn accepts(self, actual: Self) -> bool {
        matches!(self, Self::Parameter(_)) || self == actual
    }
}

// Infer the kind of an unbounded generic from its file inputs. An
// effect alone cannot introduce a handle or determine its policy.
pub fn supplies(ty: &TypeName, name: &str) -> bool {
    matches!(ty.name.as_str(), "AppendFile" | "&mut AppendFile")
        && matches!(ty.args.as_slice(), [arg] if arg.name == name)
}

// Each call binds the callee's parameters to policies in the caller's
// scope. Only the required effects change. Both engines share one body.
pub fn instantiate(
    aliases: &Aliases,
    caller: &Signature,
    callee: &Signature,
    args: &[(Ty, &Span)],
    effects: &mut [Effect],
) -> Result<()> {
    if callee.file_parameters.is_empty() {
        return Ok(());
    }
    let mut bindings: Vec<Option<(Policy, Span)>> = vec![None; callee.file_parameters.len()];
    for ((_, ty), &(actual, span)) in callee.captures.iter().chain(&callee.params).zip(args) {
        let Ty::AppendFile(Policy::Parameter(i)) = *ty else {
            continue;
        };
        let Ty::AppendFile(got) = actual else {
            unreachable!("checked file argument")
        };
        if let Some((want, first)) = &bindings[i] {
            if *want != got {
                let name = |p: Policy| p.name(aliases, &caller.file_parameters);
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
                    format!(
                        "this file sets {} to {}",
                        callee.file_parameters[i],
                        name(*want)
                    ),
                ));
            }
        } else {
            bindings[i] = Some((got, span.clone()));
        }
    }
    for effect in effects {
        if let Effect::FsAppend(Policy::Parameter(i)) = *effect {
            *effect = Effect::FsAppend(bindings[i].as_ref().expect("scope has a file input").0);
        }
    }
    Ok(())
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
                .command_with_files(
                    &[b"test", b"data"],
                    &mut io::empty(),
                    &mut io::sink(),
                    &mut io::sink(),
                    &mut System,
                    &[&|b| record(1, b), &|b| record(2, b)],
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
