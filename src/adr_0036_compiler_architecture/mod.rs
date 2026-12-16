mod dump;
mod interpret;
mod lower;
mod resolve;

use crate::{
    data::*,
    diagnostic::{Error, Result},
    effects::{Effect, HostService},
};

pub struct Program {
    pub(crate) aliases: crate::aliases::Aliases,
    pub signatures: Vec<Signature>,
    pub bodies: Vec<Body>,
    pub command: Option<usize>,
    pub services: Vec<HostService>,
    pub interfaces: Vec<crate::effects::Service>,
}

#[cfg(test)]
pub fn compile(source: &str) -> Result<Program> {
    compile_saved(
        crate::syntax::parse(source)?,
        Default::default(),
        false,
        None,
    )
}

pub(crate) struct Graphs {
    pub defs: crate::effects::Definitions,
    pub signatures: Vec<Signature>,
    pub functions: Vec<lower::Lowered>,
}

#[cfg(test)]
pub(crate) fn lower_source(source: &str) -> Result<Graphs> {
    lower_declarations(crate::syntax::parse(source)?, Default::default(), None)
}

fn lower_declarations(
    declarations: Vec<crate::syntax::Declaration>,
    visibility: crate::explicit::sources::Visibility,
    hints: Option<(&crate::explicit::sources::Sources, bool)>,
) -> Result<Graphs> {
    let resolve::Resolved {
        mut signatures,
        mut trees,
        mut defs,
    } = resolve::resolve(declarations, visibility)?;
    let instances = resolve::instances::resolve(&mut defs, &mut signatures, &trees)?;
    for sig in &signatures {
        if sig.can_raise() {
            if sig.name == "main"
                || (defs.aliases.visibility.root_report(sig)
                    && !signatures.iter().any(|s| s.name == "main"))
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
    let functions =
        resolve::instances::lower_all(&defs, &mut signatures, &mut trees, instances, hints)?;
    Ok(Graphs {
        defs,
        signatures,
        functions,
    })
}

pub fn compile_saved(
    declarations: Vec<crate::syntax::Declaration>,
    visibility: crate::explicit::sources::Visibility,
    trace: bool,
    cache: Option<&crate::adr_0038_cache_lifetime::Cache>,
) -> Result<Program> {
    compile_observed(declarations, visibility, trace, cache, None, |_, _| {})
}

pub(crate) fn compile_observed(
    declarations: Vec<crate::syntax::Declaration>,
    visibility: crate::explicit::sources::Visibility,
    trace: bool,
    cache: Option<&crate::adr_0038_cache_lifetime::Cache>,
    hints: Option<(&crate::explicit::sources::Sources, bool)>,
    mut before_erasure: impl FnMut(usize, &Body),
) -> Result<Program> {
    let start = std::time::Instant::now();
    let Graphs {
        defs,
        signatures,
        functions,
    } = lower_declarations(declarations, visibility, hints)?;
    let (mut bodies, stream_loops): (Vec<_>, Vec<_>) = functions
        .into_iter()
        .map(|l| (l.body, l.stream_loops))
        .unzip();
    if crate::adr_0069_compilation_targets::current().bits == 32 {
        for body in &bodies {
            for inst in body.blocks.values().flat_map(|b| &b.instructions) {
                if let Op::Array(_, n) = inst.op
                    && n > u32::MAX as usize
                {
                    return Err(Error::new(
                        body.sites[inst.site].clone(),
                        "array length does not fit usize",
                    ));
                }
            }
        }
    }
    let main = signatures.iter().find(|f| f.name == "main");
    if let Some(main) = main.or_else(|| {
        signatures
            .iter()
            .find(|f| defs.aliases.visibility.root_report(f))
    }) && (!main.predicates.is_empty() || !main.limits.is_empty())
    {
        return Err(Error::new(
            main.span.clone(),
            "host arguments must be validated by the entry point",
        ));
    }
    let command = signatures.iter().position(|f| {
        let mut arguments = false;
        let mut allocator = false;
        f.name == "main"
            && matches!(f.result, Ty::Int | Ty::Never | Ty::Unit)
            && f.callbacks.is_empty()
            && f.params.iter().all(|(_, ty)| match ty {
                Ty::Arguments => !std::mem::replace(&mut arguments, true),
                Ty::Allocator(_) => !std::mem::replace(&mut allocator, true),
                Ty::AppendFile(_) | Ty::AppendDir(_) | Ty::Capability(..) => true,
                Ty::SelfRef(..) => crate::host::device(&defs.aliases, *ty).is_some(),
                _ => false,
            })
    });
    let mut services = Vec::new();
    if let Some(main) = main {
        for &effect in &main.needs {
            if let Effect::User(index) = effect {
                let service = &defs.services[index];
                let host = command
                    .and_then(|_| HostService::bind(&defs, index))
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
    let order = crate::adr_0044_pure_functions::validate(
        &signatures,
        &bodies,
        &defs.services,
        &defs.aliases,
    )?;
    for (index, body) in bodies.iter_mut().enumerate() {
        crate::termination::tail_calls(index, &signatures[index], body);
    }
    let call_order = crate::termination::check_calls(&signatures, &mut bodies)?;
    crate::restrictions::check(
        &signatures,
        &bodies,
        &defs.services,
        &defs.aliases.visibility,
    )?;
    crate::adr_0005_suspension::check(&signatures, &bodies)?;
    for (body, loops) in bodies.iter().zip(stream_loops) {
        for (head, span) in loops {
            crate::termination::stream_loop(body, head, &bodies, &defs.services, &span)?;
        }
    }
    let mut program = Program {
        signatures,
        bodies,
        command,
        services,
        interfaces: defs.services,
        aliases: defs.aliases,
    };
    crate::host::validate(&program)?;
    // Resolve host claims before consulting or publishing any proof.
    crate::adr_0069_compilation_targets::validate(&program)?;
    let rules = crate::adr_0033_checked_paths::Rules::classify(
        &program.aliases,
        &program.signatures,
        &program.bodies,
        &defs.constants,
    );
    let mut ready = vec![false; program.bodies.len()];
    let mut transfers = Vec::new();
    let literals = Error::collect(order.into_iter().map(|index| {
        let signatures = &program.signatures;
        let sig = &signatures[index];
        let body = &mut program.bodies[index];
        let checks = crate::refinements::check(sig, body, signatures, &program.interfaces, &program.aliases, &rules)?;
        crate::moves::check(body)?;
        crate::cleanup::check(body, sig, signatures, &program.interfaces, &program.aliases)?;
        crate::adr_0044_pure_functions::expand(body, signatures)?;
        let exhausted = program.evaluate_bounds(index, &ready, trace);
        let explain = |error: Error| match &exhausted {
            Some(site) => error.related(site.clone(), "inconclusive literal evaluation, work limit reached here, used the helper contract"),
            None => error,
        };
        let signatures = &program.signatures;
        let sig = &signatures[index];
        let body = &mut program.bodies[index];
        let mut proofs = crate::adr_0054_borrow_conditions::Proofs {
            signature: sig,
            cache,
            remaining: crate::constraints::BUDGET,
            trace,
        };
        crate::adr_0060_loan_analysis::check(body, &mut proofs, signatures, &program.interfaces, &program.aliases).map_err(explain)?;
        let remaining = proofs.remaining;
        let forwarding = crate::constraints::check(
            body,
            &sig.span,
            trace.then_some(sig.name.as_str()),
            cache,
            remaining,
        ).map_err(explain)?;
        transfers.extend(forwarding.into_iter().map(|(to, site)| crate::termination::Transfer { from: index, to, site }));
        before_erasure(index, body);
        crate::adr_0032_compile_time_enforcement::erase(body, &checks.redundant);
        ready[index] = body.callees().all(|(callee, _)| ready[callee]);
        Ok(checks.literals)
    }))?;
    crate::termination::check_cycles(transfers)?;
    program.fold_comptime(call_order, cache, trace)?;
    // Predicate declarations can follow their callers. Only execute
    // checked, erased bodies, even on a hit in the arithmetic cache.
    Error::collect(
        literals
            .into_iter()
            .map(|checks| program.check_literals(checks, trace)),
    )?;
    // After source checks, both engines consume the same tagged returns.
    for sig in program.signatures.iter_mut().chain(
        program
            .interfaces
            .iter_mut()
            .flat_map(|s| &mut s.operations),
    ) {
        if sig.can_raise() {
            sig.result = sig.outcome()?;
        }
    }
    if trace {
        eprintln!("checked program in {:?}", start.elapsed());
    }
    Ok(program)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod inventory;
