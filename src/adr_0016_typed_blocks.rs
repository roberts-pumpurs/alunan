use crate::{
    data::{BlockId, LocalId, Span, Ty},
    diagnostic::{Error, Result},
};

#[derive(Clone)]
pub struct Attempt {
    pub declaration: Span,
    pub dest: LocalId,
    pub join: BlockId,
    pub scope: usize,
}

impl Attempt {
    pub fn new(
        ty: Ty,
        declaration: &Span,
        dest: LocalId,
        join: BlockId,
        scope: usize,
    ) -> Result<Self> {
        if !matches!(ty, Ty::Result(..)) {
            return Err(Error::new(
                declaration.clone(),
                "attempt requires a Result type",
            ));
        }
        Ok(Self {
            declaration: declaration.clone(),
            dest,
            join,
            scope,
        })
    }
}

pub fn check(
    aliases: &crate::aliases::Aliases,
    brands: &[String],
    expected: Ty,
    actual: Ty,
    site: &Span,
    declaration: &Span,
) -> Result<()> {
    if actual != expected {
        return Err(Error::new(
            site.clone(),
            crate::identity::mismatch(expected, actual, brands).unwrap_or_else(|| {
                format!(
                    "block expects {}, found {}",
                    expected.name(aliases),
                    actual.name(aliases)
                )
            }),
        )
        .related(declaration.clone(), "declared block type"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    const NESTED: &str = include_str!("../tests/programs/attempt.alu");

    #[test]
    fn nested_attempts_check_the_nearest_boundary_and_declared_tail() {
        let narrow = include_str!("../tests/programs/attempt-narrow.alu");
        for (src, reason) in [
            (narrow.to_owned(), "cannot propagate BoundsError"),
            (
                narrow.replace("attempt -> Result<u8, Overflow>", "attempt"),
                "expected `->`",
            ),
            (
                narrow.replace("attempt -> Result<u8, Overflow>", "attempt -> u8"),
                "attempt requires a Result",
            ),
            (
                NESTED.replace("Ok(found)", "found"),
                "block expects Result<Bool, OutOfMemory>, found Bool",
            ),
            (
                NESTED.replace("-> Bool { args.len() == 1 }", "-> Bool { 1 }"),
                "block expects Bool",
            ),
            (
                NESTED.replace(
                    "attempt -> Result<Bool, OutOfMemory>",
                    "-> Result<Bool, OutOfMemory>",
                ),
                "cannot propagate OutOfMemory",
            ),
            (
                NESTED.replace("Ok(found)", "return 3;"),
                "without Buffer.free",
            ),
        ] {
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
        compile(&narrow.replace(
            "attempt -> Result<u8, Overflow>",
            "attempt -> Result<u8, Overflow | BoundsError>",
        ))
        .unwrap();
    }

    #[test]
    fn nested_attempts_check_paths_reachable_only_after_an_error() {
        for (src, site) in [
            (
                include_str!("../tests/programs/attempt-unsafe.alu"),
                "bytes[0]",
            ),
            (
                include_str!("../tests/programs/attempt-handler.alu"),
                "buf[n]",
            ),
        ] {
            let error = compile(src).err().unwrap();
            assert_eq!(&src[error.span], site);
            assert!(error.message.contains("byte index"));
        }
    }

    #[test]
    fn nested_attempts_do_not_intercept_a_function_return() {
        let source = "fn main(args: &[Bytes]) -> Int {
            let result = attempt -> Result<Bool, BoundsError> {
                if args.len() > 0 { return 7; }
                Ok(false)
            };
            discard move result;
            2
        }";
        let p = compile(source).unwrap();
        assert_eq!(
            p.command(
                &[b"test"],
                &mut std::io::empty(),
                &mut vec![],
                &mut vec![],
                &mut crate::allocation::System
            ),
            Some(7)
        );
    }
}
