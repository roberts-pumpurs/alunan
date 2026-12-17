use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
    syntax::{Expr, Kind},
};

fn read_only(ty: Ty) -> bool {
    use crate::ownership::Access;
    match ty {
        Ty::Receiver(_, _, Access::Exclusive) => false,
        Ty::Receiver(..) | Ty::SelfRef(..) | Ty::Fields(..) => ty.writes().is_none(),
        Ty::Record(_) => !ty.owns_resource(),
        Ty::FieldRef
        | Ty::SelectedField(..)
        | Ty::ResultRef
        | Ty::Parameter(_)
        | Ty::Variable
        | Ty::ByteArray
        | Ty::ByteRef(Access::Exclusive)
        | Ty::SelectedStorage(_, Access::Exclusive)
        | Ty::RecoveryPair(..)
        | Ty::SlicePair
        | Ty::RustOwner(_)
        | Ty::OwnedFile(_)
        | Ty::Capability(..)
        | Ty::AppendDir(_)
        | Ty::AppendFile(_)
        | Ty::Arena
        | Ty::Allocator(_)
        | Ty::Buffer(_) => false,
        // A Unit success can still return an owner in Err.
        Ty::Result(success, _) => !ty.holds_buffer() && read_only(success.ty()),
        Ty::ResultPair(_) | Ty::Union(_) => true,
        Ty::ByteRef(Access::Shared)
        | Ty::SelectedStorage(_, Access::Shared)
        | Ty::Optional(_)
        | Ty::Text
        | Ty::Bytes
        | Ty::Arguments
        | Ty::TextParts
        | Ty::RecordSlice(_)
        | Ty::Never
        | Ty::Enum(_)
        | Ty::Bool
        | Ty::Error(_)
        | Ty::BorrowedError(_)
        | Ty::Int
        | Ty::U8
        | Ty::U32
        | Ty::U64
        | Ty::I64
        | Ty::Float
        | Ty::Usize
        | Ty::Unit => true,
    }
}

pub fn check_catch(sig: &Signature, site: &Span) -> Result<()> {
    if sig.receiver_access == crate::ownership::Access::Exclusive
        || !sig.captures.is_empty()
        || sig.params.iter().any(|(_, ty)| !read_only(*ty))
        || sig.needs.iter().any(|e| {
            !matches!(
                e,
                Effect::Panic | Effect::Raise(_) | Effect::Abort | Effect::Stall | Effect::User(_)
            )
        })
    {
        return Err(
            Error::new(site.clone(), "catch requires a read-only validator").related(
                sig.span.clone(),
                "catch inside the helper before changing shared state",
            ),
        );
    }
    Ok(())
}

pub fn code(info: &Expr) -> Result<u8> {
    if let Kind::Call(name, args) = &info.kind
        && name == "PanicInfo"
        && let [arg] = args.as_slice()
        && let Kind::Constant(code, Ty::Usize | Ty::U8) = arg.kind
        && let Ok(code) = u8::try_from(code)
    {
        return Ok(code);
    }
    Err(Error::new(
        info.span.clone(),
        "expected PanicInfo(code) with a literal code from 0 to 255",
    ))
}

#[cfg(test)]
mod tests {
    use crate::{
        compiler::compile,
        data::{Exit, Op},
    };

    fn rejects(src: &str, message: &str) {
        let error = compile(src).err().unwrap();
        assert!(
            error.message.contains(message),
            "{error:?} expected {message}"
        );
    }

    #[test]
    fn pending_close_cannot_move_a_cleanup_owner_into_a_read_only_catch() {
        let src = include_str!("../tests/programs/pending-close-catch.alu");
        rejects(src, "catch requires a read-only validator");
        let plain = src
            .replace(
                "<A>(outcome: Result<Unit, (File<A>, Issue)>)",
                "(outcome: Result<Unit, Issue>)",
            )
            .replace("Err((file, _))", "Err(_)");
        compile(&plain).unwrap();
    }

    #[test]
    fn catches_protect_only_the_validator_and_preserve_abort() {
        let src = "fn stop() -> Unit needs Panic, Abort { abort() }
            fn main(argv: &[Bytes]) -> Int needs Abort {
                match handle stop() with CatchPanic { Ok(_) => 0, Err(_: PanicInfo) => 1 }
            }";
        let p = compile(src).unwrap();
        assert!(
            p.command_outcome(
                &[b"p"],
                &mut std::io::empty(),
                &mut vec![],
                &mut vec![],
                &mut crate::allocation::System
            )
            .unwrap()
            .is_err()
        );
        rejects(
            &src.replace("Int needs Abort", "Int"),
            "stop requires Abort",
        );
        rejects(
            "fn f(n: usize) -> Unit needs Panic {} fn g() -> usize needs Panic { 0 }
            fn test() -> Unit { discard handle f(g()) with CatchPanic; }",
            "g can panic",
        );
        rejects(
            "fn f(n: usize) -> Unit needs Panic {} fn g() -> usize needs Panic { 0 }
            fn test() -> Unit { discard handle f(g()?) with CatchPanic; }",
            "g requires Panic",
        );
        rejects(
            "fn main(argv: &[Bytes]) -> Int needs Panic { 0 }",
            "entry point",
        );
        rejects(
            "fn f() -> Unit { panic(PanicInfo(0)) }",
            "panic requires Panic",
        );
        rejects(
            "fn f() -> Unit needs Panic { panic(PanicInfo(256)) }",
            "0 to 255",
        );
        rejects(
            "fn f() -> Unit needs Panic, Stdout {} fn g() -> Unit needs Stdout { discard handle f() with CatchPanic; }",
            "read-only validator",
        );
        rejects(
            "fn f(a: &mut [u8]) -> Unit needs Panic {} fn g() -> Unit {
            let mut a = [0u8; 8]; discard handle f(&mut a) with CatchPanic;
        }",
            "read-only validator",
        );
        rejects(
            "fn f() -> Unit needs Panic { panic(PanicInfo(1)) }
            fn apply<E>(cb: fn() needs E) -> Unit needs E { cb()?; }
            fn outer() -> Unit needs Panic { apply(f); }",
            "apply can panic",
        );
        rejects(
            "effect Test { fn op() -> Unit; }
            handler Bad implements Test { fn op() -> Unit needs Panic { panic(PanicInfo(1)) } }",
            "inside the handler",
        );
    }

    #[test]
    fn panic_paths_must_release_moved_owners_even_inside_an_attempt() {
        let src = "fn fail() -> Unit needs Panic { panic(PanicInfo(9)) }
            fn consume<A>(b: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Panic, Free<A> {
                errdefer Buffer.free(move b, alloc);
                discard attempt -> Result<Unit, PanicInfo> { fail()?; Ok(()) };
                Buffer.free(move b, alloc);
            }";
        for code in [
            src.to_owned(),
            src.replace("fail()?;", "if true { panic(PanicInfo(9)); }"),
        ] {
            let p = compile(&code).unwrap();
            let exits = p.bodies[1]
                .blocks
                .values()
                .filter(|block| matches!(block.exit, Exit::Return(_)))
                .collect::<Vec<_>>();
            assert_eq!(exits.len(), 2);
            for block in exits {
                assert_eq!(
                    block
                        .instructions
                        .iter()
                        .filter(|i| matches!(i.op, Op::Free { .. }))
                        .count(),
                    1
                );
            }
            rejects(
                &code.replace("errdefer Buffer.free(move b, alloc);", ""),
                "without Buffer.free",
            );
        }
    }

    #[test]
    fn panic_codes_are_not_proven_zero_by_the_error_edge() {
        rejects("fn f() -> Unit needs Panic { panic(PanicInfo(7)) }
            fn g() -> u8 {
                let r = attempt -> Result<Unit, PanicInfo> { (handle f() with CatchPanic)?; Ok(()) };
                match move r { Ok(_) => b'x', Err(info: PanicInfo) => b\"x\"[info.code()] }
            }", "index");
    }
}
