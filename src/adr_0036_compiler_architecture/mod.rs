mod interpret;
mod lower;
mod resolve;

use crate::{
    data::*,
    diagnostic::{Error, Result},
    effects::{Effect, HostService},
};

pub struct Program {
    pub signatures: Vec<Signature>,
    pub bodies: Vec<Body>,
    pub command: Option<usize>,
    pub services: Vec<HostService>,
    pub interfaces: Vec<crate::effects::Service>,
}

#[cfg(test)]
pub fn compile(source: &str) -> Result<Program> {
    compile_saved(source, false, None)
}

pub fn compile_saved(
    source: &str,
    trace: bool,
    cache: Option<&crate::adr_0038_cache_lifetime::Cache>,
) -> Result<Program> {
    let start = std::time::Instant::now();
    let resolve::Resolved {
        mut signatures,
        trees,
        mut defs,
    } = resolve::resolve(crate::syntax::parse(source)?)?;
    let instances = resolve::instances::resolve(&mut defs, &mut signatures, &trees)?;
    for sig in &signatures {
        if sig.can_raise() {
            if sig.name == "main"
                || (sig.name == "report" && !signatures.iter().any(|s| s.name == "main"))
            {
                return Err(Error::new(
                    sig.span.clone(),
                    format!(
                        "use {} before leaving the entry point",
                        sig.escaping().next().unwrap().catch_name(&defs.aliases)
                    ),
                ));
            }
            sig.outcome()?;
        }
    }
    let (mut bodies, stream_loops): (Vec<_>, Vec<_>) =
        Error::collect(instances.iter().enumerate().map(|(i, instance)| {
            lower::lower(&defs, &signatures, i, &trees[instance.source], instance)
        }))?
        .into_iter()
        .map(|l| (l.body, l.stream_loops))
        .unzip();
    let main = signatures.iter().find(|f| f.name == "main");
    if let Some(main) = main.or_else(|| signatures.iter().find(|f| f.name == "report"))
        && (!main.predicates.is_empty() || !main.limits.is_empty())
    {
        return Err(Error::new(
            main.span.clone(),
            "host arguments must be validated by the entry point",
        ));
    }
    let command = signatures.iter().position(|f| {
        f.name == "main"
            && matches!(f.result, Ty::Int | Ty::Never)
            && matches!(
                f.params.as_slice(),
                [(_, Ty::Arguments)] | [(_, Ty::Arguments), (_, Ty::Allocator(_))]
            )
    });
    let mut services = Vec::new();
    if let Some(main) = main {
        for &effect in &main.needs {
            if let Effect::User(index) = effect {
                let service = &defs.services[index];
                let host = command
                    .and_then(|_| HostService::bind(service))
                    .ok_or_else(|| {
                        Error::new(
                            main.span.clone(),
                            format!("main requires a handler for {}", service.name),
                        )
                        .related(
                            service.operations[0].span.clone(),
                            "no matching host service for this declaration",
                        )
                    })?;
                services.push(host);
            }
        }
    }
    for (index, body) in bodies.iter_mut().enumerate() {
        crate::termination::tail_calls(index, &signatures[index], body);
    }
    crate::termination::check_calls(&bodies)?;
    crate::adr_0005_suspension::check(&signatures, &bodies)?;
    for (body, loops) in bodies.iter().zip(stream_loops) {
        for (head, span) in loops {
            crate::termination::stream_loop(body, head, &bodies, &defs.services, &span)?;
        }
    }
    Error::collect(signatures.iter().zip(&mut bodies).map(|(sig, body)| {
        crate::refinements::check(sig, body, &signatures)?;
        crate::moves::check(body)?;
        crate::cleanup::check(body, sig, &signatures)?;
        let mut proofs = crate::adr_0054_borrow_conditions::Proofs {
            signature: sig,
            remaining: crate::constraints::BUDGET,
            trace,
        };
        crate::adr_0060_loan_analysis::check(body, &mut proofs, &signatures, &defs)?;
        crate::constraints::check(
            body,
            &sig.span,
            trace.then_some(sig.name.as_str()),
            cache,
            proofs.remaining,
        )?;
        for block in body.blocks.values_mut() {
            block.instructions.retain(|i| {
                !matches!(
                    i.op,
                    Op::CheckDecrease(_)
                        | Op::CheckPredicate(..)
                        | Op::SnapshotLimit(_)
                        | Op::AssumeLimit(..)
                        | Op::CheckLimit(..)
                        | Op::CheckRead(..)
                        | Op::CheckEscape(..)
                        | Op::CheckCallbackExit(_)
                        | Op::ReserveRelease(_)
                        | Op::CheckLive(_)
                        | Op::ForgetCounter
                )
            });
        }
        Ok(())
    }))?;
    // After source checks, both engines consume the same tagged returns.
    for sig in signatures
        .iter_mut()
        .chain(defs.services.iter_mut().flat_map(|s| &mut s.operations))
    {
        if sig.can_raise() {
            sig.result = sig.outcome()?;
        }
    }
    if trace {
        eprintln!("checked program in {:?}", start.elapsed());
    }
    Ok(Program {
        signatures,
        bodies,
        command,
        services,
        interfaces: defs.services,
    })
}

#[cfg(test)]
mod tests;
