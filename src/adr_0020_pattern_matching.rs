use crate::{
    aliases::Aliases,
    data::{Errors, Span, Success, Ty},
    diagnostic::{Error, Result},
    stream::Failure,
    syntax::{Arm, Pattern},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Case {
    Ok(Option<bool>),
    Err(Errors),
}

impl Case {
    pub fn matches(self, result: std::result::Result<usize, Failure>) -> bool {
        match (self, result) {
            (Self::Ok(value), Ok(n)) => value.is_none_or(|b| b == (n != 0)),
            (Self::Err(member), Err(error)) => {
                member
                    == match error {
                        Failure::Read(_) | Failure::LineTooLong => Errors::READ,
                        Failure::Write(_) => Errors::WRITE,
                        Failure::OutOfMemory => Errors::MEMORY,
                        Failure::Full => Errors::FULL,
                        Failure::Overflow => Errors::OVERFLOW,
                        Failure::Panic(_) => Errors::PANIC,
                        Failure::BoundsError => Errors::BOUNDS,
                    }
            }
            _ => false,
        }
    }

    fn name(self) -> String {
        match self {
            Self::Ok(Some(b)) => format!("Ok({b})"),
            Self::Ok(None) => "Ok(_)".into(),
            Self::Err(e) => format!("Err(error: {})", e.name()),
        }
    }
}

#[derive(Clone, Copy)]
pub enum Test {
    Bool(bool),
    Result(Case, Success),
}

pub fn coverage(ty: Ty, arms: &[Arm], aliases: &Aliases, span: &Span) -> Result<Vec<Test>> {
    if ty == Ty::Bool {
        let mut seen = [false; 2];
        let mut tests = Vec::new();
        for arm in arms {
            let (None, Pattern::Bool(value)) = (&arm.variant, &arm.pattern) else {
                return Err(Error::new(
                    arm.span.clone(),
                    "expected true or false for a Bool match",
                ));
            };
            if seen[*value as usize] {
                return Err(Error::new(
                    arm.span.clone(),
                    format!("unreachable duplicate {value} arm"),
                ));
            }
            seen[*value as usize] = true;
            tests.push(Test::Bool(*value));
        }
        for value in [false, true] {
            if !seen[value as usize] {
                return Err(Error::new(
                    span.clone(),
                    format!("missing match arm for {value}"),
                ));
            }
        }
        return Ok(tests);
    }
    let Ty::Result(success, errors) = ty else {
        return Err(Error::new(span.clone(), "match expects a Bool or Result"));
    };
    let mut remaining = if success == Success::BOOL {
        vec![Case::Ok(Some(true)), Case::Ok(Some(false))]
    } else {
        vec![Case::Ok(None)]
    };
    remaining.extend(
        Errors::MEMBERS
            .iter()
            .filter(|(_, e)| errors.contains(*e))
            .map(|(_, e)| Case::Err(*e)),
    );
    let mut cases = vec![];
    for arm in arms {
        let case = match (arm.variant.as_deref(), &arm.pattern) {
            (Some("Ok"), Pattern::Bool(b)) => Case::Ok(Some(*b)),
            (Some("Ok"), Pattern::Binding(_, None)) => Case::Ok(None),
            (Some("Err"), Pattern::Binding(_, Some(name))) => Case::Err(
                aliases
                    .errors(name)
                    .ok_or_else(|| Error::new(arm.span.clone(), "unknown error member"))?,
            ),
            _ => {
                return Err(Error::new(
                    arm.span.clone(),
                    "expected Ok(value) or Err(error: Type)",
                ));
            }
        };
        let before = remaining.len();
        remaining.retain(|c| *c != case && !(case == Case::Ok(None) && matches!(c, Case::Ok(_))));
        if remaining.len() == before {
            return Err(Error::new(
                arm.span.clone(),
                "unreachable or invalid Result pattern",
            ));
        }
        cases.push(Test::Result(case, success));
    }
    if let Some(missing) = remaining.first() {
        return Err(Error::new(
            span.clone(),
            format!("missing match arm for {}", missing.name()),
        ));
    }
    Ok(cases)
}

#[cfg(test)]
mod tests {
    use crate::{compiler::compile, stream::Failure};
    use std::io;

    const SOURCE: &str = include_str!("../tests/programs/match.alu");

    #[test]
    fn result_arms_select_once_and_preserve_the_error_payload() {
        let p = compile(SOURCE).unwrap();
        for (x, want) in [
            (&b""[..], Ok(true)),
            (b"x", Err(Failure::Write(io::ErrorKind::BrokenPipe))),
            (b"xx", Ok(false)),
            (b"xxx", Ok(true)),
        ] {
            assert_eq!(p.stream(x, &mut io::empty(), &mut vec![]), Some(want));
        }
    }

    #[test]
    fn result_arms_must_cover_the_input_and_move_it_once() {
        let incomplete = include_str!("../tests/programs/incomplete.alu");
        for (s, reason) in [
            (incomplete.to_owned(), "WriteError"),
            (SOURCE.replace("Ok(true) =>", "Ok(false) =>"), "unreachable"),
            (SOURCE.replace("Ok(false) => Ok(true),", ""), "Ok(false)"),
            (SOURCE.replace("move result", "result"), "use move"),
            (
                SOURCE.replace(
                    "match move",
                    "if x.len() == 1 { discard move result; } match move",
                ),
                "moved result",
            ),
            (SOURCE.replace("=> Ok(false)", "=> false"), "same type"),
        ] {
            let err = compile(&s).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn boolean_matches_check_coverage_arm_types_and_selected_loans() {
        let missing = include_str!("../tests/programs/incomplete-bool.alu");
        let valid = include_str!("../tests/programs/boolean-match.alu");
        compile(valid).unwrap();
        compile(&missing.replace("true => false", "true => false, false => true")).unwrap();
        for (src, reason) in [
            (missing.to_string(), "missing match arm for false"),
            (
                missing.replace("true => false", "true => false, true => true"),
                "duplicate true",
            ),
            (
                missing.replace("true => false", "true => false, false => 2"),
                "same type",
            ),
            (
                missing.replace("true => false", "Ok(true) => false"),
                "expected true or false",
            ),
            (
                valid.replace("right[0] =", "left[0] ="),
                "invalidate borrowed bytes",
            ),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(error.message.contains(reason), "{error:?}");
        }
    }
}

#[cfg(test)]
mod match_ownership {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../tests/programs/borrow-result.alu");

    #[test]
    fn only_a_consuming_pattern_may_transfer_the_buffer() {
        let src = include_str!("../tests/programs/borrow-result-stale.alu")
            .replace("discard Stdout.line(view);", "");
        compile(&src).unwrap();
        compile(&src.replace("Ok(data) => data.bytes()", "Ok(_) => b\"\"")).unwrap();
        for (s, reason) in [
            (src.replace("let mut result", "let result"), "let mut"),
            (src.replace("match &mut", "match &"), "mutable buffer"),
            (
                src.replace("data.clear()", "Buffer.free(move data, alloc)"),
                "free a borrowed buffer",
            ),
            (
                src.replace("data.clear()", "discarded(move data, alloc)")
                    + "fn discarded<A>(data: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> { Buffer.free(move data, alloc); }",
                "transfer a borrowed buffer",
            ),
            (
                src.replace("data.clear()", "-> Unit { discard move result; () }"),
                "already borrowed",
            ),
            (
                src.replace("match &mut", "let other = move result; match &mut"),
                "moved result",
            ),
            (
                SOURCE.replace(
                    "match move result",
                    "let owner = move result; discard Stdout.line(before); match move owner",
                ),
                "invalidate borrowed bytes",
            ),
            (
                include_str!("../tests/programs/match.alu")
                    .replace("match move result", "match &result"),
                "borrowed error",
            ),
        ] {
            let error = compile(&s).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn scalar_payload_can_be_read_before_the_owner_moves() {
        let src = "fn read(a: usize) -> usize {
            let result = checkedAdd(a, 1);
            let n = match &result { Ok(value) => value, Err(_: Overflow) => 0 };
            match move result { Ok(_) => n, Err(_: Overflow) => 0 }
        }";
        compile(src).unwrap();
        let err = compile(&src.replace("match &result", "match move result"))
            .err()
            .unwrap();
        assert!(err.message.contains("moved result"), "{err:?}");
    }
}
