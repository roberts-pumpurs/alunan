use crate::{
    data::{Span, Ty},
    diagnostic::{Error, Result},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResultPair {
    successes: [crate::data::Scalar; 2],
    errors: [crate::data::Errors; 2],
}

impl ResultPair {
    pub fn new(parts: [Ty; 2], site: &Span) -> Result<Self> {
        use crate::data::Success;
        let [
            Ty::Result(Success::Scalar(a), left),
            Ty::Result(Success::Scalar(b), right),
        ] = parts
        else {
            return Err(Error::new(
                site.clone(),
                "expected two Results with scalar success values",
            ));
        };
        Ok(Self {
            successes: [a, b],
            errors: [left, right],
        })
    }

    pub fn types(self) -> [Ty; 2] {
        std::array::from_fn(|i| {
            Ty::Result(
                crate::data::Success::Scalar(self.successes[i]),
                self.errors[i],
            )
        })
    }
}

pub fn success_type(
    aliases: &crate::aliases::Aliases,
    result: Ty,
    boundary: Ty,
    declaration: &Span,
    site: Span,
) -> Result<Ty> {
    let Ty::Result(success, errors) = result else {
        return Err(Error::new(site, "`?` requires a Result value"));
    };
    if !matches!(boundary, Ty::Result(_, allowed) if allowed.contains(errors)) {
        let errors = match boundary {
            Ty::Result(_, allowed) => errors.except(allowed),
            _ => errors,
        }
        .name(aliases);
        return Err(
            Error::new(site, format!("cannot propagate {errors} here")).related(
                declaration.clone(),
                format!("this boundary cannot return {errors}"),
            ),
        );
    }
    Ok(success.ty())
}

pub fn failure(
    aliases: &crate::aliases::Aliases,
    arg: &crate::syntax::Expr,
    errors: crate::data::Errors,
) -> Result<crate::stream::Failure> {
    use crate::{data::Errors, stream::Failure, syntax::Kind};
    use std::io::ErrorKind;
    if errors.contains(Errors::PANIC) && matches!(&arg.kind, Kind::Call(n, _) if n == "PanicInfo") {
        return crate::adr_0048_panic_recovery::code(arg).map(Failure::Panic);
    }
    let (family, variant) = match &arg.kind {
        Kind::Member(receiver, variant) => match &receiver.kind {
            Kind::Name(name) => (name.as_str(), variant.as_str()),
            _ => ("", ""),
        },
        Kind::Name(name) => (name.as_str(), ""),
        _ => ("", ""),
    };
    if !variant.is_empty() && aliases.enums().any(|(_, name, _)| name == family) {
        let (member, index) = aliases.variant(family, variant, &arg.span)?;
        if errors.contains(member) {
            return Ok(Failure::Variant(member, index));
        }
    }
    match (family, variant) {
        ("WriteError", "BrokenPipe") if errors.contains(Errors::WRITE) => {
            Ok(Failure::Write(ErrorKind::BrokenPipe))
        }
        ("WriteError", "Full") if errors.contains(Errors::WRITE) => {
            Ok(Failure::Write(ErrorKind::StorageFull))
        }
        ("ReadError", "Failed") if errors.contains(Errors::READ) => {
            Ok(Failure::Read(ErrorKind::Other))
        }
        ("ReadError", "LineTooLong") if errors.contains(Errors::READ) => Ok(Failure::LineTooLong),
        ("OutOfMemory", "") if errors.contains(Errors::MEMORY) => Ok(Failure::OutOfMemory),
        ("Full", "") if errors.contains(Errors::FULL) => Ok(Failure::Full),
        ("Overflow", "") if errors.contains(Errors::OVERFLOW) => Ok(Failure::Overflow),
        ("BoundsError", "") if errors.contains(Errors::BOUNDS) => Ok(Failure::BoundsError),
        _ => Err(Error::new(
            arg.span.clone(),
            format!("invalid error for {}", errors.name(aliases)),
        )),
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    use std::io;

    #[test]
    fn result_pairs_preserve_each_error_through_a_move_and_propagation() {
        let source = r#"
            fn both() -> (Result<Unit, WriteError>, Result<Unit, WriteError>) {
                (Err(WriteError.BrokenPipe), Err(WriteError.Full))
            }
            fn report(line: Bytes, pattern: Bytes) -> Result<Bool, WriteError> {
                let (a, b) = both();
                if line.len() > 0 { (move a)?; }
                (move b)?;
                Ok(true)
            }
        "#;
        let p = compile(source).unwrap();
        let reporter = p.reporter().unwrap();
        for (input, failure) in [
            (&b"x"[..], io::ErrorKind::BrokenPipe),
            (b"", io::ErrorKind::StorageFull),
        ] {
            assert_eq!(reporter.report(input, b"", &mut io::sink()), Err(failure));
        }
    }

    #[test]
    fn result_pairs_check_both_types_and_both_moves() {
        let src = include_str!("../tests/programs/try-both.alu");
        let values = include_str!("../tests/programs/pair-values.alu");
        for (bad, message) in [
            (
                src.replace("(move a, move b)", "(move a, move a)"),
                "use of a moved result",
            ),
            (
                src.replace("(move a, move b)", "(a, move b)"),
                "use move to transfer a Result",
            ),
            (src.replace("let (a, b)", "let (a, a)"), "duplicate binding"),
            (
                src.replace(
                    "let a = Output.line(first);",
                    "let a = Output.line(first)?;",
                ),
                "cannot propagate WriteError",
            ),
            (
                values.replace("let (size, last) = move pair", "let (size, last) = pair"),
                "use move to transfer a pair",
            ),
            (
                values.replace("Result<u8, BoundsError>", "Result<usize, Overflow>"),
                "expected Result<usize, Overflow>, found Result<u8, BoundsError>",
            ),
            (
                values.replace("Ok(n) => n == 3", "Ok(n) => b\"abc\"[n] == b'a'"),
                "cannot prove the byte index",
            ),
            (
                values.replace("Result<u8, BoundsError>", "Result<&str, Utf8Error>"),
                "two Results with scalar",
            ),
        ] {
            let err = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(
                err.message.contains(message),
                "{err:?} expected {message}\n{bad}"
            );
        }
    }
}
