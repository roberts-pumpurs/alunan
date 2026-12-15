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
