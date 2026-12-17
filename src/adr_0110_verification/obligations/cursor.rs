//! Try a finite scan when a repeated pull rejects counts above a literal.
//! The guard suggests a case split. Lean checks both progress and the fuel.
use super::{Map, Program, fuel};
use crate::data::{Binary, Body, Exit, Op, ResultShape, Target, Ty};

fn cutoff(pull: &Body) -> Option<usize> {
    pull.blocks.values().find_map(|block| {
        let Exit::Branch { test, yes, .. } = block.exit else {
            return None;
        };
        let [.., field, limit, compare] = block.instructions.as_slice() else {
            return None;
        };
        if let Op::Field(_, 0) = field.op
            && let Op::Constant(n) = limit.op
            && compare.op == Op::Binary(Binary::Gt, field.dest, limit.dest)
            && compare.dest == test
            && matches!(pull.blocks[yes].exit, Exit::Return(_))
        {
            return n.checked_add(1);
        }
        None
    })
}

pub(super) fn prove(program: &Program, index: usize) -> Option<String> {
    if !matches!(
        program.signatures[index].params.as_slice(),
        [(_, Ty::SelfRef(_, Some(_)))]
    ) {
        return None;
    }
    let body = &program.bodies[index];
    let repeated = body.repeated_blocks();
    let pull = repeated
        .iter()
        .flat_map(|&id| &body.blocks[id].instructions)
        .find_map(|inst| match &inst.op {
            Op::Call(Target::Function(call), ..) => Some(call.function),
            _ => None,
        })?;
    if !matches!(
        program.signatures[pull].result,
        Ty::Result(ResultShape::OptionalByte, _)
    ) || body.callees().any(|(callee, _)| callee != pull)
        || program.bodies[pull].callees().next().is_some()
    {
        return None;
    }
    let cases = cutoff(&program.bodies[pull])?;
    let cost = fuel(program, pull, &mut Map::new())?;
    // Allow one visit per successful pull and one for exhaustion.
    let mut steps = 0usize;
    for (id, block) in body.blocks.iter() {
        let visits = if repeated.contains(&id) { cases } else { 1 };
        let mut size = block.instructions.len() + 1;
        for inst in &block.instructions {
            if matches!(inst.op, Op::Call(..)) {
                size = size.checked_add(cost)?;
            }
        }
        steps = steps.checked_add(visits.checked_mul(size)?)?;
    }
    Some(format!(
        include_str!("cursor.lean"),
        cases = cases,
        steps = steps
    ))
}
