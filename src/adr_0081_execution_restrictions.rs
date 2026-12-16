//! An implementation must promise at least as much as its interface.
//! Local handling changes the required provider, never the active promises.
use crate::{
    data::*,
    diagnostic::{Error, Result},
    effects::{Effect, Provider, Service},
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Behavior {
    Wait,
    Stall,
    Suspend,
    Panic,
    Abort,
    Alloc,
    Free,
    Reset,
    Raise,
    Stdin,
    Stdout,
    Stderr,
}
pub type Promises = BTreeSet<Behavior>;

pub fn parse(words: Vec<String>, site: &Span) -> Result<Promises> {
    use Behavior::*;
    let mut promises = Promises::new();
    for word in words {
        let rule = match word.as_str() {
            "Wait" => Wait,
            "Stall" => Stall,
            "Suspend" => Suspend,
            "Panic" => Panic,
            "Abort" => Abort,
            "Alloc" => Alloc,
            "Free" => Free,
            "Reset" => Reset,
            "Raise" => Raise,
            "Stdin" => Stdin,
            "Stdout" => Stdout,
            "Stderr" => Stderr,
            _ => {
                return Err(Error::new(
                    site.clone(),
                    format!("unknown execution restriction {word}"),
                ));
            }
        };
        if !promises.insert(rule) {
            return Err(Error::new(
                site.clone(),
                format!("duplicate restriction {word}"),
            ));
        }
    }
    Ok(promises)
}
pub fn require(actual: &Signature, expected: &Signature, site: &Span) -> Result<()> {
    if let Some(rule) = expected.forbids.difference(&actual.forbids).next() {
        return Err(Error::new(
            site.clone(),
            format!("{} must promise forbids {rule:?}", actual.name),
        )
        .related(
            expected.span.clone(),
            format!("{} requires this guarantee", expected.name),
        )
        .related(actual.span.clone(), "missing execution promise"));
    }
    Ok(())
}
// A forwarded effect parameter is still unknown. Either the enclosing
// signature or this callback must exclude a conflicting substitution.
pub fn forward(
    callee: &Signature,
    enclosing: &Signature,
    callback: &Callback,
    operation: &Signature,
    site: &Span,
) -> Result<()> {
    use Behavior::*;
    if matches!(callback.effects, CallbackEffects::Pure) {
        return Ok(());
    }
    for rule in callee.forbids.difference(&enclosing.forbids) {
        if *rule == Wait || operation.forbids.contains(rule) {
            continue;
        }
        if matches!(rule, Panic | Raise) && matches!(callback.effects, CallbackEffects::NoRaise(_))
        {
            continue;
        }
        return Err(Error::new(
            site.clone(),
            format!("forwarding `{}` may require {rule:?}", callback.name),
        )
        .related(callback.span.clone(), "callback effects declared here")
        .related(
            callee.span.clone(),
            format!("{} forbids {rule:?}", callee.name),
        ));
    }
    Ok(())
}
pub fn needs(
    sig: &Signature,
    defs: &crate::effects::Definitions,
    effects: &[Effect],
) -> Result<()> {
    use Behavior::*;
    if sig.forbids.is_empty() {
        return Ok(());
    }
    for effect in effects {
        let rule = match effect {
            Effect::Foreign(index) => {
                let name = &defs.aliases.visibility.rust.dependencies[*index].effect;
                return Err(Error::new(
                    sig.span.clone(),
                    format!("{name} cannot establish an execution restriction"),
                ));
            }
            Effect::Panic => Panic,
            Effect::Abort => Abort,
            Effect::Suspend => Suspend,
            Effect::Stall => Stall,
            Effect::Raise(_) => Raise,
            Effect::Alloc(_) | Effect::RustAlloc => Alloc,
            Effect::Free(_) | Effect::RustFree => Free,
            Effect::Reset => Reset,
            Effect::Stdout => Stdout,
            Effect::Stderr => Stderr,
            Effect::Stdin => Stdin,
            Effect::User(i) if defs.services[*i].name == "zzAluHostStdout" => Stdout,
            Effect::User(i) if defs.services[*i].name == "zzAluHostStderr" => Stderr,
            Effect::User(_) | Effect::File(..) => continue,
        };
        if sig.forbids.contains(&rule) {
            return Err(Error::new(
                sig.span.clone(),
                format!("{} both needs and forbids {rule:?}", sig.name),
            ));
        }
    }
    Ok(())
}
pub fn check(
    signatures: &[Signature],
    bodies: &[Body],
    services: &[Service],
    visibility: &crate::explicit::sources::Visibility,
) -> Result<()> {
    use Behavior::*;
    for (sig, body) in signatures.iter().zip(bodies) {
        if sig.forbids.is_empty() {
            continue;
        }
        // A Never function can run an event loop without declaring Stall.
        // Progress to the next service request does not bound the loop.
        if sig.forbids.contains(&Stall)
            && let Some((_, event)) = body.event_loops.iter().next()
        {
            return Err(
                Error::new(event.site.clone(), "event loop violates forbids Stall")
                    .related(sig.span.clone(), "execution restricted here"),
            );
        }
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            let span = &body.sites[inst.site];
            let at_exit = |err: Error| {
                if let Some(&(_, site)) = body.cleanup_exits.iter().find(|(id, _)| *id == inst.dest)
                {
                    err.related(
                        body.sites[site].clone(),
                        "this exit runs the deferred release",
                    )
                } else {
                    err
                }
            };
            let deny = |rule: Behavior, op: &str| -> Result<()> {
                if sig.forbids.contains(&rule) {
                    return Err(Error::new(
                        span.clone(),
                        format!("{op} violates forbids {rule:?}"),
                    )
                    .related(sig.span.clone(), "execution restricted here"));
                }
                Ok(())
            };
            match &inst.op {
                Op::Call(target, ..) => {
                    let Some(callee) = target.signature(signatures, services) else {
                        continue;
                    };
                    // The admitted Rust scan itself has no restricted behavior.
                    // Its callback is the only variable part of the promise.
                    if let Target::Function(call) = target
                        && visibility.toolchain(&callee.span)
                        && let Some((_, import)) = visibility.rust.function(&callee.name)
                        && import.visitor().is_some()
                    {
                        let selected = match call.providers[0] {
                            Provider::Local(i) => {
                                &signatures[body.installations[i].methods[0].function]
                            }
                            Provider::Parameter(i) => {
                                let cb = &sig.callbacks[i - sig.callback_offset()];
                                &services[cb.service].operations[0]
                            }
                        };
                        require(selected, sig, span)?;
                    } else if let Target::Operation {
                        provider,
                        service,
                        slot,
                    } = *target
                    {
                        if let Provider::Local(i) = provider {
                            let selected =
                                &signatures[body.installations[i].methods[slot].function];
                            require(selected, sig, span)?;
                        } else if visibility.toolchain(&callee.span) {
                            let name = crate::host::name(&services[service].name);
                            if name == "Stderr" {
                                deny(Stderr, name)?;
                            }
                            if name == "Stdout" {
                                deny(Stdout, name)?;
                            }
                            if name == "Threads"
                                && callee.name == "count"
                                && matches!(
                                    crate::adr_0069_compilation_targets::current().backend,
                                    crate::adr_0069_compilation_targets::Backend::Linux(_)
                                )
                            {
                                deny(Alloc, "Threads.count")?;
                                deny(Free, "Threads.count")?;
                            }
                            if !crate::host::chip_service(name)
                                && !(name == "Threads" && callee.name == "stopping")
                            {
                                deny(Wait, name)?;
                            }
                        } else {
                            require(callee, sig, span)?;
                        }
                    } else {
                        require(callee, sig, span).map_err(at_exit)?;
                    }
                }
                Op::Read(_) => {
                    deny(Wait, "read")?;
                    deny(Stdin, "read")?;
                }
                Op::Write(channel, _) => {
                    deny(Wait, "write")?;
                    deny(
                        match channel {
                            LineOutput::Stdout => Stdout,
                            LineOutput::Stderr => Stderr,
                        },
                        "write",
                    )?;
                }
                Op::OpenFile { .. }
                | Op::CloseFile(..)
                | Op::FileAppend(..)
                | Op::SyncFile(..)
                | Op::FileAppendSome(..)
                | Op::FileRead(..) => deny(Wait, "file operation")?,
                Op::Append {
                    allocator: Some(_), ..
                }
                | Op::Concat(..) => {
                    deny(Alloc, "allocation")?;
                    deny(Wait, "allocator")?;
                }
                Op::Free { .. } => {
                    deny(Free, "release").map_err(at_exit)?;
                    deny(Wait, "allocator release").map_err(at_exit)?;
                }
                Op::Abort => deny(Abort, "abort")?,
                Op::Reset(_) => deny(Reset, "reset")?,
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    #[test]
    fn restrictions_cross_calls_local_handlers_and_callback_arguments() {
        let src="effect Log { fn see() -> Unit; }
        handler Immediate implements Log { fn see() -> Unit forbids Wait, Suspend {} }
        fn visit<E: NoRaise>(work: fn() needs E forbids Wait, Suspend) -> Unit needs E forbids Wait { work(); }
        fn record() -> Unit forbids Wait, Suspend { handle Log.see() with Immediate; }
        fn main() -> Unit { visit(record); }";
        compile(src).unwrap();
        for change in [
            src.replace("see() -> Unit forbids Wait, Suspend {}", "see() -> Unit {}"),
            src.replace(
                "fn record() -> Unit forbids Wait, Suspend",
                "fn record() -> Unit forbids Wait",
            ),
            src.replace(
                "work: fn() needs E forbids Wait, Suspend",
                "work: fn() needs E forbids Suspend",
            ),
        ] {
            let e = compile(&change).err().unwrap();
            assert!(e.message.contains("forbids"), "{e:?}");
        }
    }
    #[test]
    fn restrictions_apply_even_to_hidden_or_unreached_waits() {
        for src in [
            "fn f() -> Unit needs Stdout forbids Wait { if false { discard Stdout.line(b\"x\"); } }",
            "fn f() -> Unit needs Suspend forbids Suspend {}",
            "fn helper() -> Unit {} fn f() -> Unit forbids Wait { helper(); }",
            "effect Log { fn see() -> Unit; } fn f() -> Unit needs Log forbids Wait { Log.see(); }",
            "fn may() -> Unit needs Panic {} fn f() -> Unit forbids Panic { discard handle may() with CatchPanic; }",
        ] {
            let e = compile(src).err().unwrap();
            assert!(e.message.contains("forbids"), "{e:?}");
        }
    }
}
