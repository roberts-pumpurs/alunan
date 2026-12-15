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

pub fn coverage(ty: Ty, arms: &[Arm], aliases: &Aliases, span: &Span) -> Result<Vec<Case>> {
    let Ty::Result(success, errors) = ty else {
        return Err(Error::new(span.clone(), "match expects a Result"));
    };
    let mut remaining = if success == Success::Bool {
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
        let case = match (arm.variant.as_str(), &arm.pattern) {
            ("Ok", Pattern::Bool(b)) => Case::Ok(Some(*b)),
            ("Ok", Pattern::Binding(_, None)) => Case::Ok(None),
            ("Err", Pattern::Binding(_, Some(name))) => Case::Err(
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
        cases.push(case);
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
}
