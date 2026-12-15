//! A callback that can raise changes the return convention of its callers.
//! Share a body across all callbacks with the same control effects. Keep
//! ordinary service requirements bound at the caller, as before.
use super::*;
use crate::{
    data::Span,
    syntax::{Expr, Initializer, Kind, Statement},
};
use std::collections::HashMap;

#[derive(Default, Clone)]
pub struct Instance {
    pub source: usize,
    pub targets: HashMap<Span, usize>,
}

struct Site<'a> {
    name: &'a str,
    span: &'a Span,
    args: &'a [Expr],
}

fn calls<'a>(tree: &'a [Stmt], sites: &mut Vec<Site<'a>>) {
    for stmt in tree {
        match &stmt.kind {
            Statement::Let(_, _, Initializer::If(test, yes, no)) | Statement::If(test, yes, no) => {
                expression(test, sites);
                calls(yes, sites);
                calls(no, sites);
            }
            Statement::Let(_, _, Initializer::Value(e))
            | Statement::Unpack(_, e)
            | Statement::Annotated(_, _, _, e)
            | Statement::Defer(_, e)
            | Statement::Increment(_, e)
            | Statement::Return(e)
            | Statement::Eval(e, _)
            | Statement::Tail(e) => expression(e, sites),
            Statement::Store(a, b) => {
                expression(a, sites);
                expression(b, sites);
            }
            Statement::While(test, body) => {
                expression(test, sites);
                calls(body, sites);
            }
            Statement::Loop(body) => calls(body, sites),
            Statement::Break
            | Statement::Let(_, _, Initializer::Copy(_) | Initializer::Array(..)) => {}
        }
    }
}

fn expression<'a>(expr: &'a Expr, sites: &mut Vec<Site<'a>>) {
    match &expr.kind {
        Kind::TextParts(parts) => {
            for part in parts {
                expression(part, sites);
            }
        }
        Kind::Call(name, args) => {
            sites.push(Site {
                name,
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
        Kind::Block { body, .. } => calls(body, sites),
        Kind::Match(input, arms) => {
            expression(input, sites);
            for arm in arms {
                expression(&arm.value, sites);
            }
        }
        Kind::Construct(_, _, e)
        | Kind::Try(e, _)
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
        | Kind::Binary(_, a, b) => {
            expression(a, sites);
            expression(b, sites);
        }
        Kind::Applied(_)
        | Kind::Name(_)
        | Kind::Borrow(_)
        | Kind::Shared(_)
        | Kind::Move(_)
        | Kind::Constant(..)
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
        s.callback && s.operations[0].needs == op.needs && op.matches_operation(&s.operations[0])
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

pub fn resolve(
    defs: &mut Definitions,
    signatures: &mut Vec<Signature>,
    trees: &[Vec<Stmt>],
) -> Result<Vec<Instance>> {
    let mut instances: Vec<_> = (0..trees.len())
        .map(|source| Instance {
            source,
            ..Instance::default()
        })
        .collect();
    if !signatures.iter().any(|s| !s.callbacks.is_empty())
        || !signatures.iter().any(Signature::can_raise)
    {
        return Ok(instances);
    }
    let names = signatures
        .iter()
        .enumerate()
        .map(|(i, s)| (s.name.clone(), i))
        .collect::<HashMap<_, _>>();
    let mut variants = HashMap::new();
    let mut caller = 0;
    while caller < instances.len() {
        let mut sites = vec![];
        calls(&trees[instances[caller].source], &mut sites);
        for site in sites {
            let Some(&base) = names.get(site.name) else {
                continue;
            };
            if signatures[base].callbacks.is_empty()
                || signatures[caller]
                    .callbacks
                    .iter()
                    .any(|cb| cb.name == site.name)
            {
                continue;
            }
            let mut sig = signatures[base].clone();
            let mut changed = false;
            for cb in &mut sig.callbacks {
                let Some(Expr {
                    kind: Kind::Name(name),
                    span,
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
                        if sig.needs.iter().any(|other| other.raised() == e.raised()) {
                            return Err(Error::new(
                                span.clone(),
                                "Panic and Raise<PanicInfo> cannot share one signature yet",
                            ));
                        }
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
                sig.callbacks
                    .iter()
                    .map(|cb| cb.service)
                    .collect::<Vec<_>>(),
            );
            let target = *variants.entry(key).or_insert_with(|| {
                let id = signatures.len();
                signatures.push(sig);
                instances.push(Instance {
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

// Keep the abstract helper for checking even if no type implements its
// bound. Only the concrete copies can be reached from a program entry.
pub fn specialize(
    defs: &mut Definitions,
    signatures: &mut Vec<Signature>,
    instances: &mut Vec<Instance>,
) {
    for base in 0..signatures.len() {
        let Some((position, (_, Ty::Receiver(bound, None)))) = signatures[base]
            .params
            .iter()
            .enumerate()
            .find(|(_, (_, t))| matches!(t, Ty::Receiver(..)))
        else {
            continue;
        };
        let bound = *bound;
        for implementation in &defs.traits[bound].implementations {
            let record = implementation.record;
            let mut sig = signatures[base].clone();
            sig.params[position].1 = Ty::Receiver(bound, Some(record));
            sig.name = format!("{}<{}>", sig.name, defs.aliases.records[record.id].name);
            defs.specializations
                .insert((base, record.id), signatures.len());
            signatures.push(sig);
            instances.push(instances[base].clone());
        }
    }
}
