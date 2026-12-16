use crate::{
    data::{BlockId, Body, LocalId, Op, Span, Target, Ty},
    diagnostic::{Error, Result},
    effects::Service,
};

pub struct EventLoop {
    pub after: BlockId,
    pub site: Span,
    pub owner: Option<(LocalId, Span)>,
}

pub fn handoff(ty: Ty) -> &'static str {
    if ty.rust_owner().is_some() {
        "release the Rust owner before this permanent handoff"
    } else if ty.owns_file() {
        "close or transfer the file before this permanent handoff"
    } else {
        "free or transfer the buffer before this permanent handoff"
    }
}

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
        Op::Read(_)
        | Op::FileRead(..)
        | Op::Write(_, _)
        | Op::OpenFile { .. }
        | Op::CloseFile(..)
        | Op::FileAppend(..)
        | Op::SyncFile(..)
        | Op::FileAppendSome(..) => true,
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
    fn handoff_checks_only_live_owners_and_only_permanent_loops() {
        let source = include_str!("../tests/programs/handoff-leak.alu");
        compile(&source.replace("defer ", "")).unwrap();
        let loop_source = source.replace("Unit needs Events, Free<A>, Stall", "Never needs Events, Free<A>")
            .replace("defer Buffer.free(move pending, alloc);", "")
            .replace("if background { pump(); }", "loop { Events.processNext(); if background { break; } } Buffer.free(move pending, alloc); pump();");
        compile(&loop_source).unwrap();
        let transferred = include_str!("../tests/programs/handoff.alu");
        let extra = transferred.replace(
            "if transfer",
            "let other: Buffer<A> = Buffer.empty(); if transfer",
        );
        let err = compile(&extra).err().unwrap();
        assert!(err.message.contains("permanent handoff"), "{err:?}");
        assert_eq!(&extra[err.span], "stop(move pending, alloc)");
    }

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
