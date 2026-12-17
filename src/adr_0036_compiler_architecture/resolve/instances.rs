//! A callback that can raise changes the return convention of its callers.
//! Share a body across all callbacks with the same control effects. Keep
//! ordinary service requirements bound at the caller, as before.
use super::super::lower::{PendingBody, Specialization};
use super::*;
use crate::{
    adr_0035_library_policies::Record,
    aliases::policies::Predicate,
    data::Span,
    syntax::{Branch, Expr, Kind, Statement},
};
use std::collections::HashMap;

#[derive(Default, Clone)]
pub struct Instance {
    pub generic: Option<Specialization>,
    pub directories: Vec<(usize, usize)>,
    pub library: bool,
    pub source: usize,
    pub targets: HashMap<Span, usize>,
}

#[derive(Default)]
struct Sites<'a> {
    grants: Vec<(&'a str, &'a str)>,
    calls: Vec<Site<'a>>,
    annotations: Vec<&'a TypeName>,
}

struct Site<'a> {
    grants: Vec<(&'a str, &'a str)>,
    name: &'a str,
    policy: Option<&'a (String, Span)>,
    span: &'a Span,
    args: &'a [Expr],
}

fn branch<'a>(branch: &'a Branch, sites: &mut Sites<'a>) {
    match branch {
        Branch::Bool(test, _)
        | Branch::Let {
            guard: Some(test), ..
        } => expression(test, sites),
        Branch::Let { guard: None, .. } => {}
    }
    calls(branch.body(), sites);
}

fn calls<'a>(tree: &'a [Stmt], sites: &mut Sites<'a>) {
    for stmt in tree {
        match &stmt.kind {
            Statement::If(yes, no) => {
                branch(yes, sites);
                if let Some(no) = no {
                    calls(no, sites);
                }
            }
            Statement::Split(_, _, e)
            | Statement::Unpack(_, e)
            | Statement::Defer(_, e)
            | Statement::Return(e)
            | Statement::Eval(e, _)
            | Statement::Tail(e) => expression(e, sites),
            Statement::LetElse(binding) => {
                sites.annotations.extend(&binding.ty);
                expression(&binding.input, sites);
                calls(&binding.arms[1].body, sites);
            }
            Statement::Let(_, _, ty, e) => {
                sites.annotations.extend(ty);
                expression(e, sites);
            }
            Statement::Store(a, _, b) => {
                expression(a, sites);
                expression(b, sites);
            }
            Statement::While(test, body) => {
                expression(test, sites);
                calls(body, sites);
            }
            Statement::Loop(body) | Statement::For(body) => calls(body, sites),
            Statement::Break => {}
        }
    }
}

fn expression<'a>(expr: &'a Expr, sites: &mut Sites<'a>) {
    match &expr.kind {
        Kind::If(yes, no) => {
            branch(yes, sites);
            calls(no, sites);
        }
        Kind::SliceLiteral(parts) => {
            for part in parts {
                expression(part, sites);
            }
        }
        Kind::Comptime(name, args) | Kind::Call(name, args) | Kind::PolicyCall(name, _, args) => {
            sites.calls.push(Site {
                grants: sites.grants.clone(),
                name,
                policy: if let Kind::PolicyCall(_, arg, _) = &expr.kind {
                    Some(arg)
                } else {
                    None
                },
                args,
                span: &expr.span,
            });
            for a in args {
                expression(a, sites);
            }
        }
        Kind::Method(receiver, _, args) => {
            expression(receiver, sites);
            for a in args {
                expression(a, sites);
            }
        }
        Kind::Block { body, .. } | Kind::AllocatorScope { body, .. } => calls(body, sites),
        Kind::GrantScope {
            directory,
            handle,
            body,
            ..
        } => {
            sites.grants.push((&handle.0, &directory.0));
            calls(body, sites);
            sites.grants.pop();
        }
        Kind::Match(input, arms) => {
            expression(input, sites);
            for arm in arms {
                calls(&arm.body, sites);
            }
        }
        Kind::Construct(_, fields) => {
            for field in fields {
                expression(&field.value, sites);
            }
        }
        Kind::Try(e, _)
        | Kind::Deref(e)
        | Kind::Not(e)
        | Kind::Member(e, _)
        | Kind::Handle(e, ..)
        | Kind::Catch(e, _) => expression(e, sites),
        Kind::Range(source, a, b) => {
            expression(source, sites);
            expression(a, sites);
            expression(b, sites);
        }
        Kind::Pair(a, b)
        | Kind::Slice(_, a, b)
        | Kind::Index(a, b)
        | Kind::And(a, b)
        | Kind::Or(a, b)
        | Kind::Binary(_, a, b) => {
            expression(a, sites);
            expression(b, sites);
        }
        Kind::Array(..)
        | Kind::Applied(_)
        | Kind::Name(_)
        | Kind::FieldLocal(_)
        | Kind::Borrow(_)
        | Kind::Shared(_)
        | Kind::Copy(_)
        | Kind::Move(_)
        | Kind::Constant(..)
        | Kind::Negative(_)
        | Kind::Text(_)
        | Kind::Bytes(_) => {}
    }
}

fn interface(defs: &mut Definitions, base: usize, needs: Vec<Effect>) -> usize {
    if needs.is_empty() {
        return base;
    }
    let mut op = defs.services[base].operations[0].clone();
    op.needs = needs;
    if let Some(id) = defs.services.iter().position(|s| {
        s.callback
            && op.forbids == s.operations[0].forbids
            && s.operations[0].needs == op.needs
            && op.matches_operation(&s.operations[0])
    }) {
        return id;
    }
    let id = defs.services.len();
    defs.services.push(Service {
        name: format!("callback {id}"),
        callback: true,
        operations: vec![op],
    });
    id
}

// Capabilities and directories are passed by name. A directory grant
// changes the handle identity while retaining the original policy.
fn infer_policy(
    defs: &Definitions,
    caller: &Signature,
    callee: &Signature,
    site: &Site<'_>,
) -> Result<Option<Record>> {
    use crate::adr_0030_generic_scopes::Policy;
    let input = callee.path_input().or_else(|| {
        callee
            .params
            .iter()
            .position(|(_, t)| matches!(t, Ty::Capability(_, None)))
    });
    let formal = input.map(|i| callee.params[i].1);
    let input = input.map(|i| callee.argument_position(i));
    let Some(Expr {
        kind: Kind::Name(name),
        span,
    }) = input.and_then(|i| site.args.get(i))
    else {
        return Err(Error::new(
            site.span.clone(),
            format!(
                "{} requires a policy implementing {}",
                site.name,
                callee.policy.as_ref().unwrap().contract
            ),
        ));
    };
    if let Some(Ty::Capability(want, _)) = formal {
        let Some((_, Ty::Capability(actual, policy))) =
            caller.params.iter().find(|(n, _)| n == name)
        else {
            return Err(Error::new(
                span.clone(),
                "expected a borrowed capability to infer the policy",
            ));
        };
        if *actual != want {
            return Err(Error::new(
                span.clone(),
                format!(
                    "expected a {} capability, found {}",
                    defs.aliases.capabilities.name(want),
                    defs.aliases.capabilities.name(*actual)
                ),
            ));
        }
        return Ok(policy.map(|id| defs.aliases.records.by_id(id)));
    }
    let mut source = name.as_str();
    for &(handle, original) in site.grants.iter().rev() {
        if source == handle {
            source = original;
        }
    }
    let Some((_, Ty::AppendDir(scope))) = caller.params.iter().find(|(n, _)| n == source) else {
        return Err(Error::new(
            span.clone(),
            "expected an AppendDir argument to infer the path policy",
        ));
    };
    match scope.policy {
        Policy::Named(id) => Ok(Some(defs.aliases.records.by_id(id))),
        p if caller.binds_path_policy(p) => Ok(caller.policy.as_ref().unwrap().record),
        _ => Err(Error::new(
            span.clone(),
            "declare a PathPolicy bound on the directory policy",
        )),
    }
}

fn specialize(defs: &mut Definitions, sig: &mut Signature, record: Record) {
    sig.policy.as_mut().unwrap().record = Some(record);
    sig.specialize_checks(record);
    Families::specialize(defs, &mut sig.needs, record);
    sig.name = format!("{}<{}>", sig.name, defs.aliases.records.get(record).name);
}

// Scoped library functions share one parsed body. Resolve the header with
// the visitor's actual result type before checking arguments and effects.
fn visitor_result(
    defs: &Definitions,
    caller: &Signature,
    signatures: &[Signature],
    names: &HashMap<String, usize>,
    site: &Site<'_>,
) -> Result<Ty> {
    let [.., arg] = site.args else {
        return Err(Error::new(
            site.span.clone(),
            "expected a connection callback",
        ));
    };
    let (name, _) = callback_input(arg)?;
    let result = if let Some(callback) = caller.callbacks.iter().find(|c| c.name == *name) {
        defs.services[callback.service].operations[0].result
    } else {
        defs.aliases.visibility.check(name, &arg.span)?;
        let Some(&id) = names.get(name) else {
            return Err(Error::new(
                arg.span.clone(),
                format!("expected a function, found `{name}`"),
            ));
        };
        signatures[id].result
    };
    if crate::data::ResultShape::from_value(result)
        .and_then(crate::recover::CompletedValue::from_shape)
        .is_none()
    {
        return Err(Error::new(
            arg.span.clone(),
            "a connection callback must return a scalar, scalar union or fieldless enum",
        ));
    }
    Ok(result)
}

fn instantiate_visitor(
    defs: &mut Definitions,
    mut header: Header,
    result: Ty,
) -> Result<Signature> {
    let Some(parameter) = header.generics.first() else {
        return Err(Error::new(header.span, "missing visitor result parameter"));
    };
    let parameter = parameter.name.clone();
    header.generics.remove(0);
    let [
        ..,
        crate::syntax::Parameter::Callback {
            result: Some(value),
            ..
        },
    ] = header.params.as_mut_slice()
    else {
        return Err(Error::new(
            header.span,
            "expected a scoped library callback",
        ));
    };
    let mut pending = vec![value, &mut header.result];
    while let Some(ty) = pending.pop() {
        if ty.name == parameter {
            if let Ty::Union(set) = result {
                ty.name = "|".into();
                ty.args = set
                    .members()
                    .map(|m| TypeName {
                        name: m.ty().name(&defs.aliases),
                        args: vec![],
                        bound: None,
                        span: ty.span.clone(),
                    })
                    .collect();
            } else {
                ty.name = result.name(&defs.aliases);
            }
        } else {
            pending.extend(&mut ty.args);
        }
    }
    callbacks::resolve(defs, header)
}

pub fn resolve(resolved: &mut Resolved) -> Result<Vec<Instance>> {
    let Resolved {
        defs,
        signatures,
        trees,
        scoped,
    } = resolved;
    let mut instances: Vec<_> = (0..trees.len())
        .map(|source| Instance {
            source,
            ..Instance::default()
        })
        .collect();
    let templates = scoped
        .drain(..)
        .map(|function| {
            let source = trees.len();
            trees.push(function.body);
            (function.header.name.clone(), (source, function.header))
        })
        .collect::<HashMap<_, _>>();
    let mut specializations = HashMap::new();
    let names = signatures
        .iter()
        .enumerate()
        .map(|(i, s)| (s.name.clone(), i))
        .collect::<HashMap<_, _>>();
    let mut variants = HashMap::new();
    let mut caller = 0;
    let mut checks = vec![];
    let mut checked_services = 0;
    while caller < instances.len() {
        let mut sites = Sites::default();
        calls(&trees[instances[caller].source], &mut sites);
        // Specializing a helper may have introduced a new service.
        for service in &defs.services[checked_services..] {
            checks.extend(service.operations.iter().flat_map(Signature::checks));
        }
        checked_services = defs.services.len();
        let source = &signatures[caller];
        checks.extend(source.checks());
        for annotation in sites.annotations {
            checks.extend(defs.predicate(annotation, source.policy.as_ref())?);
        }
        // A literal or a returned view can require a matcher even when
        // there is no explicit call to it. Use the same instance for both.
        for check in checks.drain(..) {
            let Predicate::Policy(base, Some(record)) = check else {
                continue;
            };
            let target = *variants
                .entry((base, Some(record.id), vec![]))
                .or_insert_with(|| {
                    let mut sig = signatures[base].clone();
                    specialize(defs, &mut sig, record);
                    let id = signatures.len();
                    signatures.push(sig);
                    instances.push(Instance {
                        source: base,
                        ..Instance::default()
                    });
                    id
                });
            defs.aliases
                .policies
                .instances
                .insert((base, record.id), target);
        }
        for site in sites.calls {
            if signatures[caller]
                .callbacks
                .iter()
                .any(|cb| cb.name == site.name)
            {
                if site.policy.is_some() {
                    return Err(Error::new(
                        site.span.clone(),
                        "a callback takes no policy argument",
                    ));
                }
                continue;
            }
            if let Some((source, header)) = templates.get(site.name) {
                defs.aliases.visibility.check(site.name, site.span)?;
                if site.policy.is_some() {
                    return Err(Error::new(
                        site.span.clone(),
                        "this function takes no policy argument",
                    ));
                }
                let ty = visitor_result(defs, &signatures[caller], signatures, &names, &site)?;
                let target = match specializations.entry((*source, ty)) {
                    std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let sig = instantiate_visitor(defs, header.clone(), ty)?;
                        let id = signatures.len();
                        signatures.push(sig);
                        instances.push(Instance {
                            source: *source,
                            ..Instance::default()
                        });
                        *e.insert(id)
                    }
                };
                instances[caller].targets.insert(site.span.clone(), target);
                continue;
            }
            let Some(&base) = names.get(site.name) else {
                continue;
            };
            defs.aliases.visibility.check(site.name, site.span)?;
            let policy = match (&signatures[base].policy, site.policy) {
                (Some(p), Some(arg)) => defs.constants.instantiate(
                    &defs.aliases,
                    p,
                    signatures[caller].policy.as_ref(),
                    arg,
                )?,
                (None, Some((_, site))) => {
                    return Err(Error::new(
                        site.clone(),
                        "this function takes no policy argument",
                    ));
                }
                (Some(_), None) => {
                    infer_policy(defs, &signatures[caller], &signatures[base], &site)?
                }
                (None, None) => None,
            };
            if let Some((_, span)) = site.policy
                && signatures[base].path_input().is_some()
                && infer_policy(defs, &signatures[caller], &signatures[base], &site)? != policy
            {
                return Err(Error::new(
                    span.clone(),
                    "explicit path policy differs from the directory argument",
                ));
            }
            if policy.is_none() && signatures[base].callbacks.is_empty() {
                continue;
            }
            let mut sig = signatures[base].clone();
            let mut changed = false;
            if let Some(record) = policy {
                specialize(defs, &mut sig, record);
                changed = true;
            }
            for cb in &mut sig.callbacks {
                let Some(Expr {
                    kind: Kind::Name(name),
                    ..
                }) = site.args.get(cb.position)
                else {
                    continue;
                };
                if !cb.open() {
                    continue;
                }
                let needs = if let Some(actual) = signatures[caller]
                    .callbacks
                    .iter()
                    .find(|c| c.name == *name)
                {
                    defs.services[actual.service].operations[0].needs.clone()
                } else if let Some(&actual) = names.get(name.as_str()) {
                    signatures[actual].escaping().collect()
                } else {
                    continue;
                };
                if needs.is_empty() {
                    continue;
                }
                for &e in &needs {
                    if !sig.needs.contains(&e) {
                        sig.needs.push(e);
                    }
                }
                cb.service = interface(defs, cb.service, needs);
                changed = true;
            }
            if !changed {
                continue;
            }
            let key = (
                base,
                policy.map(|r| r.id),
                sig.callbacks
                    .iter()
                    .map(|cb| cb.service)
                    .collect::<Vec<_>>(),
            );
            let target = *variants.entry(key).or_insert_with(|| {
                let id = signatures.len();
                signatures.push(sig);
                instances.push(Instance {
                    directories: sig_directories(&signatures[id]),
                    library: false,
                    source: base,
                    ..Instance::default()
                });
                id
            });
            instances[caller].targets.insert(site.span.clone(), target);
        }
        caller += 1;
    }
    Ok(instances)
}

fn sig_directories(sig: &Signature) -> Vec<(usize, usize)> {
    let Some(record) = sig.policy.as_ref().and_then(|p| p.record) else {
        return vec![];
    };
    (0..sig.file_parameters.len())
        .filter(|&i| sig.binds_path_policy(crate::adr_0030_generic_scopes::Policy::Parameter(i)))
        .map(|i| (i, record.id))
        .collect()
}

impl Instance {
    pub fn directory(&self, policy: crate::adr_0030_generic_scopes::Policy) -> Option<usize> {
        use crate::adr_0030_generic_scopes::Policy;
        match policy {
            Policy::Named(r) => Some(r),
            Policy::Parameter(i) => self
                .directories
                .iter()
                .find(|(slot, _)| *slot == i)
                .map(|&(_, r)| r),
        }
    }
}

// Specialize only directory inputs. Writers need no pattern. Keep the
// template signature so repeated parameters and local annotations still
// use the same abstract policy during checking.
#[derive(Default)]
struct Directories(HashMap<(usize, Vec<usize>), usize>);
impl Directories {
    fn bind(
        &mut self,
        caller: usize,
        target: &mut usize,
        args: impl Iterator<Item = Ty>,
        signatures: &mut Vec<Signature>,
        instances: &mut Vec<Instance>,
    ) {
        use crate::adr_0030_generic_scopes::Policy;
        let base = *target;
        let sig = &signatures[base];
        if sig.file_parameters.is_empty() {
            return;
        }
        let mut bindings = vec![];
        for ((_, formal), actual) in sig.params.iter().zip(args) {
            if let Ty::AppendDir(scope) = *formal
                && let Policy::Parameter(i) = scope.policy
            {
                if sig.binds_path_policy(scope.policy) {
                    // This specialization already follows the inferred
                    // policy, including all predicates used by the body.
                    continue;
                }
                let Ty::AppendDir(p) = actual else {
                    unreachable!("checked directory argument")
                };
                let Some(record) = instances[caller].directory(p.policy) else {
                    return;
                };
                bindings.push((i, record));
            }
        }
        if bindings.is_empty() {
            return;
        }
        let key = (base, bindings.iter().map(|&(_, id)| id).collect());
        *target = *self.0.entry(key).or_insert_with(|| {
            let id = signatures.len();
            let mut instance = instances[base].clone();
            instance.directories.extend(bindings);
            instances.push(instance);
            signatures.push(signatures[base].clone());
            id
        });
    }
}

// Check source signatures and queue newly inferred specializations.
// Lowering fixes the receiver type even through a forwarding helper.
// Queue each concrete (helper, record) once, before checking recursion.
pub fn lower_all(
    defs: &Definitions,
    signatures: &mut Vec<Signature>,
    trees: &mut Vec<Vec<Stmt>>,
    mut instances: Vec<Instance>,
    mut diagnostics: Option<super::super::Diagnostics<'_>>,
) -> Result<Vec<super::super::lower::Lowered>> {
    use crate::data::{Op, Target};
    let mut variants = HashMap::new();
    for template in defs.generic_functions.values() {
        let (generic, signature) = Specialization::abstract_body(defs, template)?;
        instances.push(Instance {
            generic: Some(generic),
            source: signatures.len(),
            ..Instance::default()
        });
        signatures.push(signature);
    }
    let mut directories = Directories::default();
    let mut results = Vec::with_capacity(instances.len());
    while results.len() < instances.len() {
        let i = results.len();
        let instance = &instances[i];
        let (lints, suspension_sites) = match &mut diagnostics {
            Some(d) => (d.lints.as_deref_mut(), d.suspension_sites.as_deref_mut()),
            None => (None, None),
        };
        let lints = lints.filter(|_| {
            !instance.library
                && instance.source == i
                && defs.aliases.visibility.root_source(&signatures[i].span)
        });
        let mut result = super::super::lower::lower(
            defs,
            signatures,
            i,
            match &instance.generic {
                Some(generic) => &defs.generic_functions[&generic.name].body,
                None => &trees[instance.source],
            },
            instance,
            lints,
            suspension_sites.filter(|_| !instance.library),
        );
        if instance.library {
            let site = &signatures[i].span;
            result = result.map_err(|e| {
                Error::new(
                    site.clone(),
                    format!("invalid library definition: {}", e.message),
                )
            });
            if let Ok(lowered) = &mut result {
                lowered.body.sites.relocate(site);
            }
        }
        if let Ok(lowered) = &mut result {
            for (signature, body) in lowered.pending.drain(..) {
                let mut instance = Instance::default();
                match body {
                    PendingBody::Library(body) => {
                        instance.source = trees.len();
                        instance.library = true;
                        trees.push(body);
                    }
                    PendingBody::Generic(generic) => {
                        instance.source = signatures.len();
                        instance.generic = Some(generic);
                    }
                }
                instances.push(instance);
                signatures.push(signature);
            }
        }
        if let Ok(lowered) = &mut result
            && !defs.traits.is_empty()
        {
            let body = &mut lowered.body;
            for inst in body.blocks.values_mut().flat_map(|b| &mut b.instructions) {
                let Op::Call(Target::Function(call), args, _) = &mut inst.op else {
                    continue;
                };
                let base = call.function;
                let bindings = &signatures[base].receiver_effects.bindings;
                if bindings.is_empty() {
                    continue;
                }
                let receivers = bindings
                    .keys()
                    .filter_map(|&position| {
                        let Ty::Receiver(bound, Some(record), access) =
                            body.locals[args[position]].0
                        else {
                            return None;
                        };
                        Some((position, bound, record, access))
                    })
                    .collect::<Vec<_>>();
                if receivers.len() != bindings.len() {
                    // Forwarding between still-abstract helpers.
                    continue;
                }
                let key = receivers
                    .iter()
                    .map(|(_, _, record, _)| record.id)
                    .collect::<Vec<_>>();
                call.function = *variants.entry((base, key)).or_insert_with(|| {
                    let mut sig = signatures[base].clone();
                    let mut names = vec![];
                    for (position, bound, record, access) in receivers {
                        sig.params[position].1 = Ty::Receiver(bound, Some(record), access);
                        let scheme = &sig.receiver_effects;
                        scheme.extend(
                            &scheme.bindings[&position],
                            defs.traits[bound].selected(record),
                            &mut sig.needs,
                        );
                        names.push(defs.aliases.records.get(record).name.clone());
                    }
                    sig.name = format!("{}<{}>", sig.name, names.join(", "));
                    let id = signatures.len();
                    signatures.push(sig);
                    instances.push(instances[base].clone());
                    id
                });
            }
        }
        if let Ok(lowered) = &mut result {
            let body = &mut lowered.body;
            for inst in body.blocks.values_mut().flat_map(|b| &mut b.instructions) {
                if let Op::Call(Target::Function(call), args, _) = &mut inst.op {
                    directories.bind(
                        i,
                        &mut call.function,
                        args.iter().map(|&id| body.locals[id].0),
                        signatures,
                        &mut instances,
                    );
                }
            }
            for (slot, types) in lowered.directory_callbacks.drain(..) {
                let target = &mut body.installations[slot].methods[0].function;
                directories.bind(i, target, types.into_iter(), signatures, &mut instances);
            }
        }
        results.push(result);
    }
    if let Some(diagnostics) = diagnostics
        && (diagnostics.show_hints || results.iter().any(Result::is_err))
    {
        for (i, result) in results.iter().enumerate() {
            if let Ok(lowered) = result
                && instances[i].source == i
                && !instances[i].library
            {
                for (site, value) in &lowered.match_gaps {
                    let line = 1 + diagnostics.sources.text[..site.start].matches('\n').count();
                    let location = defs.aliases.visibility.location(site, line);
                    eprintln!(
                        "note: {value} reaches `_` because the range at {location} excludes it"
                    );
                }
                crate::adr_0065_contract_narrowing::suggest(
                    diagnostics.sources,
                    defs,
                    &signatures[i],
                    &lowered.required,
                );
            }
        }
    }
    Error::collect(results)
}
