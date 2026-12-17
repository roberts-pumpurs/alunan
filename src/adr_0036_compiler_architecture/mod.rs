mod dump;
mod interpret;
pub(crate) use interpret::{RecordValue, replay};
mod lower;
mod resolve;

use crate::{
    data::*,
    diagnostic::{Error, Result},
    effects::{Effect, HostService},
};

pub const ENTRY_ERROR: &str =
    "expected one root fn main with launch inputs and result Unit, Int or Never";

pub struct Program {
    pub(crate) aliases: crate::aliases::Aliases,
    pub signatures: Vec<Signature>,
    pub bodies: Vec<Body>,
    pub command: Option<usize>,
    pub services: Vec<HostService>,
    pub interfaces: Vec<crate::effects::Service>,
}

// Isolate the functions under test from their command's library imports.
#[cfg(test)]
pub fn helpers(source: &str) -> &str {
    source.split_once("\nfn main<").unwrap().0
}

#[cfg(test)]
pub fn compile(source: &str) -> Result<Program> {
    let sources = crate::explicit::sources::Sources::single("test.alu".as_ref(), source.into());
    compile_observed(
        crate::syntax::parse(source)?,
        Default::default(),
        false,
        None,
        Some(Diagnostics {
            sources: &sources,
            show_hints: false,
            suspension_sites: None,
            lints: None,
        }),
        |_, _| {},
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

pub(crate) struct Diagnostics<'a> {
    pub sources: &'a crate::explicit::sources::Sources,
    pub show_hints: bool,
    pub suspension_sites: Option<&'a mut Vec<Span>>,
    pub lints: Option<&'a mut Vec<crate::lint::Fact>>,
}

fn lower_declarations(
    declarations: Vec<crate::syntax::Declaration>,
    visibility: crate::explicit::sources::Visibility,
    diagnostics: Option<Diagnostics<'_>>,
) -> Result<Graphs> {
    let mut resolved = resolve::resolve(declarations, visibility)?;
    let instances = resolve::instances::resolve(&mut resolved)?;
    let resolve::Resolved {
        mut signatures,
        mut trees,
        mut defs,
        ..
    } = resolved;
    for sig in &signatures {
        if sig.can_raise() {
            if sig.name == "main" {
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
    let functions = resolve::instances::lower_all(
        &mut defs,
        &mut signatures,
        &mut trees,
        instances,
        diagnostics,
    )?;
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
    diagnostics: Option<Diagnostics<'_>>,
    mut before_erasure: impl FnMut(usize, &Body),
) -> Result<Program> {
    let start = std::time::Instant::now();
    let Graphs {
        defs,
        signatures,
        functions,
    } = lower_declarations(declarations, visibility, diagnostics)?;
    let mut cursors: Vec<Vec<_>> = (0..functions.len()).map(|_| Vec::new()).collect();
    let (mut bodies, loops): (Vec<_>, Vec<_>) = functions
        .into_iter()
        .map(|l| (l.body, (l.stream_loops, l.cursor_loops)))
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
    let command = signatures.iter().position(|f| f.name == "main");
    let mut services = Vec::new();
    if let Some(index) = command {
        let main = &signatures[index];
        crate::adr_0072_program_entry_points::check(main, &defs.aliases)?;
        for &effect in &main.needs {
            if let Effect::User(index) = effect {
                let service = &defs.services[index];
                let host = HostService::bind(&defs, index).ok_or_else(|| {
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
    if loops
        .iter()
        .any(|(streams, steps)| !streams.is_empty() || !steps.is_empty())
    {
        let reads = crate::termination::StreamReads::new(&bodies, &defs, &call_order);
        for (caller, (streams, steps)) in loops.into_iter().enumerate() {
            for (head, span) in streams {
                reads.stream_loop(&bodies[caller], head, &span)?;
            }
            for (method, proof) in steps {
                if signatures[caller].needs.contains(&Effect::Stall)
                    && matches!(
                        signatures[method].result,
                        Ty::Result(ResultShape::OptionalByte, _)
                    )
                    && reads.on_item(method)
                {
                    continue;
                }
                if proof.counters.is_empty() {
                    return Err(Error::new(
                        proof.header,
                        "cannot prove cursor progress without a successful read on every Some return",
                    ));
                }
                cursors[method].push(proof);
            }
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
            &cursors[index],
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
