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

pub fn check(callee: &Signature, site: &Span, route: &Route) -> Result<()> {
    if *route == Route::Catch {
        return crate::adr_0048_panic_recovery::check_catch(callee, site);
    }
    if matches!(callee.result, Ty::Result(..)) {
        return Err(Error::new(
            site.clone(),
            format!(
                "{} can return a Result and panic, catch it with CatchPanic before using `?`",
                callee.name
            ),
        )
        .related(callee.span.clone(), "two possible failures declared here"));
    }
    if *route == Route::Bare {
        return Err(Error::new(
            site.clone(),
            format!(
                "{} can panic, add `?` to forward it or handle the call with CatchPanic",
                callee.name
            ),
        )
        .related(callee.span.clone(), "Panic declared here"));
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
