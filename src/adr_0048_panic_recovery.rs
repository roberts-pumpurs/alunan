use crate::{
    data::{Errors, Signature, Span, Success, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
    syntax::{Expr, Kind},
};

// Only a callee that declares Panic changes its calling convention.
// A returned Result remains the payload of the outer success.
pub fn outcome(sig: &Signature) -> Result<Ty> {
    let Some(success) = Success::from_value(sig.result).filter(|_| !sig.result.holds_buffer())
    else {
        return Err(Error::new(
            sig.span.clone(),
            "Panic currently requires a scalar or scalar Result return type",
        ));
    };
    Ok(Ty::Result(success, Errors::PANIC))
}

pub fn check_catch(sig: &Signature, site: &Span) -> Result<()> {
    if !sig.callbacks.is_empty()
        || sig
            .params
            .iter()
            .any(|(_, ty)| matches!(ty, Ty::ByteArray | Ty::Allocator(_) | Ty::Buffer(_)))
        || sig
            .needs
            .iter()
            .any(|e| !matches!(e, Effect::Panic | Effect::Abort | Effect::Stall))
    {
        return Err(
            Error::new(site.clone(), "CatchPanic requires a read-only validator").related(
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
            fn apply<E>(cb: fn() needs E) -> Unit needs E { cb(); }
            fn outer() -> Unit needs Panic { apply(f); }",
            "inside the callback",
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
