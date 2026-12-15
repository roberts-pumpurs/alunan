use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
};

#[derive(PartialEq, Eq)]
pub enum Route {
    Bare,
    Forward,
    Catch,
}

pub fn check(
    aliases: &crate::aliases::Aliases,
    callee: &Signature,
    site: &Span,
    route: &Route,
) -> Result<()> {
    if *route == Route::Catch {
        return crate::adr_0048_panic_recovery::check_catch(callee, site);
    }
    let effect = callee.escaping().next().unwrap();
    let action = if effect == crate::effects::Effect::Panic {
        "panic"
    } else {
        "raise"
    };
    let catch = effect.catch_name(aliases);
    if matches!(callee.result, Ty::Result(..)) {
        return Err(Error::new(
            site.clone(),
            format!(
                "{} can return a Result and {action}, catch it with {catch} before using `?`",
                callee.name
            ),
        )
        .related(callee.span.clone(), "two possible failures declared here"));
    }
    if *route == Route::Bare {
        return Err(Error::new(
            site.clone(),
            format!(
                "{} can {action}, add `?` to forward it or handle the call with {catch}",
                callee.name
            ),
        )
        .related(
            callee.span.clone(),
            if action == "panic" {
                "Panic declared here"
            } else {
                "Raise declared here"
            },
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn mixed_calls_require_a_catch_before_either_marker() {
        let src = include_str!("../tests/programs/panic-mixed.alu");
        for call in [
            "mixed(argv.len())",
            "mixed(argv.len())?",
            "mixed(argv.len())??",
        ] {
            let src = src.replace("handle mixed(argv.len()) with CatchPanic", call);
            let error = compile(&src).err().unwrap();
            assert!(
                error.message.contains("catch it with CatchPanic"),
                "{error:?}"
            );
            assert_eq!(&src[error.span], "mixed(argv.len())");
        }
    }
}

#[cfg(test)]
mod callbacks {
    use crate::compiler::compile;

    #[test]
    fn callback_bound_applies_to_every_use_of_the_effect_parameter() {
        let src = include_str!("../tests/programs/callback-bound.alu");
        compile(src).unwrap();
        let pure = src
            .replace(" -> Unit {}", " -> Unit needs Abort { abort() }")
            .replace("Int needs Stdout", "Int needs Stdout, Abort");
        compile(&pure).unwrap();
        for (src, reason) in [
            (
                src.replace(
                    " -> Unit {}",
                    " -> Unit needs Panic { panic(PanicInfo(1)) }",
                ),
                "violates NoRaise",
            ),
            (
                src.replace("E: NoRaise", "E: NoPanic"),
                "unknown effect bound",
            ),
            (src.replace("Int needs Stdout", "Int"), "requires Stdout"),
            (src.replace("inspect(line);", "inspect(line)?;"), "Result"),
            (
                "fn useAlloc<A: NoRaise>(a: &mut Allocator<A>) -> Unit {}".into(),
                "requires a callback effect parameter",
            ),
            (
                "fn call<E: NoRaise>(cb: fn() needs E) -> Unit needs E { cb(); }
              fn forward<F>(cb: fn() needs F) -> Unit needs F { call(cb); }"
                    .into(),
                "forwarding `cb` requires `F: NoRaise`",
            ),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
        compile(
            "fn call<E: NoRaise>(cb: fn() needs E) -> Unit needs E { cb(); }
              fn forward<F: NoRaise>(cb: fn() needs F) -> Unit needs F { call(cb); }",
        )
        .unwrap();
    }

    #[test]
    fn callback_exit_checks_open_calls_and_rejects_output_inside_a_catch() {
        let src = include_str!("../tests/programs/callback-raise.alu");
        for (src, reason) in [
            (src.replace("check(n)?", "check(n)"), "callback can raise"),
            (
                src.replace("visit(n, check)?", "visit(n, check)"),
                "forwarded callback can raise",
            ),
            (
                src.replace("Bool needs Panic", "Bool needs Stdout, Panic"),
                "read-only validator",
            ),
            (
                src.replace("Catch<Issue>", "CatchPanic"),
                "requires Catch<Issue>",
            ),
            (
                src.replace(
                    "handle forward(verify, argv.len()) with Catch<Issue>",
                    "forward(verify, argv.len())?",
                ),
                "forward requires Raise<Issue>",
            ),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
        let leak = include_str!("../tests/programs/callback-skips-free.alu");
        let safe = leak.replace(
            "check(buffer.bytes())?;",
            "errdefer Buffer.free(move buffer, alloc); check(buffer.bytes())?;",
        );
        compile(&safe).unwrap();
    }
}
