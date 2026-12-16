use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Expr, Kind},
};

// A consuming call spells out the transfer in its ordinary arguments.
// Only a borrowed method supplies a receiver from the left of the dot.
pub fn receiver(callee: &Signature, name: &str, span: &Span, local: bool) -> Result<Option<Expr>> {
    let first = callee.params[0].1;
    if matches!(first, Ty::Record(_)) {
        if local {
            let suffix = if callee.params.len() > 1 { ", ..." } else { "" };
            return Err(Error::new(
                span.clone(),
                format!(
                    "{} consumes its first argument, use {}(move {name}{suffix})",
                    callee.name, callee.name
                ),
            )
            .related(callee.span.clone(), "consuming method declared here"));
        }
        return Ok(None);
    }
    if !local {
        return Err(Error::new(
            span.clone(),
            format!("call {} on a borrowed value", callee.name),
        ));
    }
    let kind = if first.writes().is_some() {
        Kind::Borrow(name.into())
    } else {
        Kind::Shared(name.into())
    };
    Ok(Some(Expr {
        kind,
        span: span.clone(),
    }))
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn acquisition_tracks_the_owner_across_moves_borrows_and_allocator_substitution() {
        let src = include_str!("../tests/programs/acquire.alu");
        let err = compile(include_str!("../tests/programs/acquire-abandoned.alu"))
            .err()
            .unwrap();
        assert!(err.message.contains("cannot discard an owned struct"));
        for (old, new, expected) in [
            (
                "let pending = acquire(alloc);",
                "let pending = acquire(alloc); discard acquire(alloc);",
                "cannot discard an owner",
            ),
            (
                "let pending = acquire(alloc);",
                "let pending = acquire(alloc); let again = move pending;",
                "use of a moved result",
            ),
            (
                "discard match &mut next",
                "discard match &next",
                "requires a mutable binding",
            ),
            (
                "Ok(file) => file.mark()",
                "Ok(file) => File.close(move file, alloc)",
                "cannot move a shared receiver",
            ),
            (
                "fn main",
                "fn wrong<X,Y>(input: Result<File<X>, OutOfMemory>, target: &mut Allocator<Y>) -> Result<File<Y>, OutOfMemory> { move input } fn main",
                "expected Y, found X",
            ),
            (
                "fn main",
                "fn wrong<X,Y>(input: Result<File<X>, OutOfMemory>, target: &mut Allocator<Y>) -> Result<File<Y>, OutOfMemory> { let value = (move input)?; Ok(move value) } fn main",
                "expected Y, found X",
            ),
        ] {
            let err = compile(&src.replace(old, new))
                .err()
                .unwrap_or_else(|| panic!("accepted {new}"));
            assert!(err.message.contains(expected), "{err:?}");
        }
        let loan = r#"let loan = match &next { Ok(file) => file.scratch.bytes(), Err(_) => b"" };"#;
        for site in ["discard match &mut next", "let status: Int"] {
            let src = src.replace(site, &format!("{loan} {site}"));
            compile(&src.replace(site, &format!("discard Stdout.line(loan); {site}"))).unwrap();
            let err = compile(&src.replace(
                "if valid { status",
                "discard Stdout.line(loan); if valid { status",
            ))
            .err()
            .unwrap();
            assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
        }
    }

    #[test]
    fn failed_close_consumes_the_owner_and_still_requires_handling_the_result() {
        let retry = include_str!("../tests/programs/failed-close-retry.alu");
        let err = compile(retry).err().unwrap();
        assert_eq!(err.span.start, retry.rfind("move file").unwrap());
        assert!(err.message.contains("moved struct"));
        let src = include_str!("../tests/programs/failed-close.alu");
        for (old, new, expected) in [
            (
                "File.close(move file, alloc)",
                "file.close(alloc)",
                "use File.close(move file",
            ),
            (
                "File.close(move file, alloc)",
                "File.close(file, alloc)",
                "use move to transfer a struct",
            ),
            (
                "let closed = File.close(move file, alloc);",
                "File.close(move file, alloc); let closed = Close.release(1);",
                "unused Result<Unit, CloseError>",
            ),
            (
                "let closed = File.close(move file, alloc);",
                "let closed = File.close(move file, alloc); discard file.read();",
                "use of a moved struct",
            ),
            (
                "Buffer.free(move scratch, alloc);",
                "",
                "owner may leave scope without Buffer.free",
            ),
            (
                "needs Close, Free<A>",
                "needs Free<A>",
                "File.close requires Close",
            ),
        ] {
            let err = compile(&src.replace(old, new))
                .err()
                .unwrap_or_else(|| panic!("accepted {new}"));
            assert!(err.message.contains(expected), "{err:?}");
        }
    }
}
