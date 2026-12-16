use crate::{
    compiler::Program,
    data::{Body, Op, Target},
    effects::{Call, Provider},
};
use std::collections::HashMap;

pub fn frame(body: &Body) -> usize {
    body.blocks
        .values()
        .flat_map(|b| &b.instructions)
        .filter_map(|inst| {
            if let Op::Array(_, n) | Op::FixedArena(n) = inst.op {
                Some(n.max(1))
            } else {
                None
            }
        })
        .sum()
}

// A handler can re-enter its caller with a different provider. Compute
// each callee's peak with the costs of its actual enclosing services.
// All operations of one service share the largest method cost.
pub fn peak(program: &Program, entry: usize) -> usize {
    let mut sizes = HashMap::new();
    visit(program, entry, vec![0; program.services.len()], &mut sizes)
}

fn visit(
    program: &Program,
    function: usize,
    parameters: Vec<usize>,
    sizes: &mut HashMap<(usize, Vec<usize>), usize>,
) -> usize {
    let key = (function, parameters);
    if let Some(&size) = sizes.get(&key) {
        return size;
    }
    let body = &program.bodies[function];
    let mut locals = Vec::new();
    let resolve = |provider, locals: &[usize]| match provider {
        Provider::Parameter(i) => key.1[i],
        Provider::Local(i) => locals[i],
    };
    // These are the same acyclic edges checked by termination::check_calls.
    // Operation calls only look up costs computed outside the installation.
    let mut cost = |call: &Call, locals: &[usize]| {
        let parameters = call.providers.iter().map(|&p| resolve(p, locals)).collect();
        visit(program, call.function, parameters, sizes)
    };
    for handler in &body.installations {
        let size = handler
            .methods
            .iter()
            .map(|method| cost(method, &locals))
            .max()
            .unwrap_or(0);
        locals.push(size);
    }
    let called = body
        .blocks
        .values()
        .flat_map(|b| &b.instructions)
        .map(|inst| match &inst.op {
            Op::Call(Target::Function(call), ..) => cost(call, &locals),
            Op::Call(Target::Operation { provider, .. }, ..) => resolve(*provider, &locals),
            _ => 0,
        })
        .max()
        .unwrap_or(0);
    let size = frame(body).saturating_add(called);
    sizes.insert(key, size);
    size
}
