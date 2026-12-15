use crate::{
    data::{BlockId, Body, Op, Span, Target, Ty},
    diagnostic::{Error, Result},
    effects::Service,
};

pub fn value(ty: Ty, span: &Span) -> Result<()> {
    if ty == Ty::Never {
        return Err(Error::new(span.clone(), "a Never call produces no value"));
    }
    Ok(())
}

// The outer event loop must request fresh work unconditionally. Its
// inner loops still pass the ordinary progress and arithmetic checks.
pub fn event_loop(body: &Body, head: BlockId, services: &[Service], span: &Span) -> Result<()> {
    if body.blocks[head].instructions.iter().any(|i| match i.op {
        Op::Read(_) | Op::Write(_) => true,
        Op::Call(Target::Operation { service, .. }, ..) => !services[service].callback,
        _ => false,
    }) {
        return Ok(());
    }
    Err(Error::new(
        span.clone(),
        "cannot prove event loop progress, expected an unconditional service request",
    ))
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn pump_has_no_normal_return_and_its_mixed_wrapper_requires_stall() {
        let source = include_str!("../tests/programs/never.alu");
        compile(source).unwrap();
        compile(&format!(
            "{source} fn forever() -> Never needs Events {{ pump() }}"
        ))
        .unwrap();
        for (src, reason) in [
            (
                include_str!("../tests/programs/never-break.alu").to_owned(),
                "can fall through",
            ),
            (source.replace("Events, Stall", "Events"), "requires Stall"),
            (
                source.replace("Unit needs Events, Stall", "Never needs Events"),
                "can fall through",
            ),
            (
                source.replace("Events.processNext();", "return ();"),
                "expected Never",
            ),
            (
                source.replace("Events.processNext();", ""),
                "event loop progress",
            ),
            (
                source.replace(
                    "Events.processNext();",
                    "Events.processNext(); let mut i = 0; while i < 1 { i += 0; }",
                ),
                "loop progress",
            ),
            (
                source.replace("pump();", "pump(); discard 0;"),
                "unreachable",
            ),
            (
                source.replace("pump();", "let value = pump();"),
                "produces no value",
            ),
            (
                source.replace("pump();", "discard pump();"),
                "produces no value",
            ),
        ] {
            let error = compile(&src).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }
}
