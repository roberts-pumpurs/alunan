use crate::{
    data::{Body, Signature},
    diagnostic::{Error, Result},
    effects::Effect,
};

// The signature is a promise even when this particular body never
// yields. Follow the acyclic graph further only to explain a rejection.
pub fn check(signatures: &[Signature], bodies: &[Body]) -> Result<()> {
    let suspends = |i: usize| signatures[i].needs.contains(&Effect::Suspend);
    let first = |i: usize| bodies[i].callees().find(|&(callee, _)| suspends(callee));
    for (i, caller) in signatures.iter().enumerate() {
        if suspends(i) {
            continue;
        }
        let Some((mut callee, site)) = first(i) else {
            continue;
        };
        let mut error = Error::new(
            site.clone(),
            format!("{} requires Suspend", signatures[callee].name),
        )
        .related(
            caller.span.clone(),
            format!("{} does not declare Suspend", caller.name),
        );
        while let Some((next, call)) = first(callee) {
            error = error.related(
                call.clone(),
                format!("{} requires Suspend here", signatures[next].name),
            );
            callee = next;
        }
        return Err(error.related(
            signatures[callee].span.clone(),
            "this signature allows suspension",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../tests/programs/suspension.alu");

    #[test]
    fn suspension_effects_are_visible_even_on_an_unreached_call() {
        compile(SOURCE).unwrap();
        compile(&SOURCE.replace(", Suspend", "")).unwrap();
        let hidden = SOURCE
            .replace(
                "fn helper() -> Unit needs Stdout, Suspend",
                "fn helper() -> Unit needs Stdout",
            )
            .replace("    write();", "    if false { write(); }");
        let err = compile(&hidden).err().unwrap();
        assert_eq!(&hidden[err.span], "write()");
        assert!(err.message.contains("write requires Suspend"));
        for invalid in [
            "handler Stop implements Suspend { fn stop() -> Unit {} }",
            "effect Suspend { fn stop() -> Unit; }",
            "fn f() -> Unit needs Suspend, Suspend {}",
            "fn f() -> Unit needs Suspend { Suspend.yield(); }",
        ] {
            assert!(compile(invalid).is_err(), "{invalid}");
        }
    }
}
