//! Use the restored count for induction when the pull tests for zero,
//! optionally rejects a large count, then selects a byte after the update.
//! Lean checks the path lengths, receiver restoration and strict decrease.
use super::{Map, Program, adr_0102_lean::Layout, fuel};
use crate::data::{Binary, Block, BlockId, Body, Exit, Op, ResultShape, Target, Ty};
use std::collections::BTreeSet;

fn guard(block: &Block) -> Option<(Binary, usize, BlockId, BlockId)> {
    let Exit::Branch { test, yes, no } = block.exit else {
        return None;
    };
    let [before @ .., field, limit, compare] = block.instructions.as_slice() else {
        return None;
    };
    // A comparison after the write selects a byte, even for "left > limit".
    if !before.iter().any(|i| matches!(i.op, Op::StoreField(..)))
        && let Op::Field(_, 0) = field.op
        && let Op::Constant(n) = limit.op
        && let Op::Binary(op, x, y) = compare.op
        && (x, y, compare.dest) == (field.dest, limit.dest, test)
    {
        return Some((op, n, yes, no));
    }
    None
}

fn upper_guard(pull: &Body, block: &Block) -> Option<(usize, BlockId)> {
    match guard(block)? {
        (Binary::Gt, n, yes, no) if matches!(pull.blocks[yes].exit, Exit::Return(_)) => {
            Some((n, no))
        }
        _ => None,
    }
}

fn bounded(body: &Body, repeated: &BTreeSet<BlockId>, cost: usize, limit: usize) -> Option<String> {
    // Allow one visit per successful pull and one for exhaustion.
    let cases = limit.checked_add(1)?;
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
    // Lean reduces the run for each count and one case above the limit.
    if steps.checked_mul(cases.checked_add(1)?)? > 4096 {
        return None;
    }
    Some(format!(
        include_str!("cursor_bounded.lean"),
        cases = cases,
        steps = steps
    ))
}

fn induction(
    body: &Body,
    layout: &Layout,
    header: BlockId,
    repeated: &BTreeSet<BlockId>,
    pull: &Body,
) -> Option<String> {
    let (Binary::Eq, 0, _, next) = guard(&pull.blocks[pull.entry])? else {
        return None;
    };
    let size = |b: &Block| b.instructions.len() + 1;
    let steps = |id| size(&pull.blocks[id]);
    let (update, guard_steps, bound) = match upper_guard(pull, &pull.blocks[next]) {
        Some((_, update)) => (
            update,
            steps(next),
            "    all_goals cases bound : Nat.ble _ _ <;> cbv\n",
        ),
        None => (next, 0, ""),
    };
    let Exit::Branch { yes, no, .. } = pull.blocks[update].exit else {
        return None;
    };
    if body.callees().count() != 2
        || ![yes, no]
            .iter()
            .all(|&id| matches!(pull.blocks[id].exit, Exit::Return(_)))
    {
        return None;
    }
    // Stop at the first possible back edge. Lean runs the remaining
    // instructions only on the path that has not reached the header.
    let success = steps(pull.entry) + guard_steps + steps(update) + steps(yes).min(steps(no));
    let extra = steps(yes).abs_diff(steps(no));
    let cycle = success
        + repeated
            .iter()
            .map(|&id| size(&body.blocks[id]))
            .sum::<usize>();

    // Follow the initial pull past its early returns to the loop.
    let mut initialized = BTreeSet::new();
    let mut prefix = success;
    let mut id = body.entry;
    while !repeated.contains(&id) {
        let block = &body.blocks[id];
        prefix += size(block);
        initialized.extend(block.instructions.iter().map(|inst| inst.dest));
        let mut next = block
            .exit
            .successors()
            .filter(|&b| !matches!(body.blocks[b].exit, Exit::Return(_)));
        id = next.next()?;
        if next.next().is_some() {
            return None;
        }
    }
    if id != header {
        return None;
    }

    // Only the owner and the Boolean assigned both before and inside the
    // loop have to survive a back edge. Quantify over all other slots.
    let flag = repeated
        .iter()
        .flat_map(|&id| &body.blocks[id].instructions)
        .map(|inst| inst.dest)
        .find(|&x| body.locals[x].0 == Ty::Bool && initialized.contains(&x))?;
    let flag = layout.slots[flag];
    let mut slots = Vec::new();
    let mut other = Vec::new();
    for i in 0..layout.slots.iter().count() {
        if i == 0 {
            slots.push("some (.cell n)".into());
        } else if i == flag {
            slots.push("some (.scalar .bool z)".into());
        } else {
            slots.push(format!("s{i}"));
            other.push(format!("s{i}"));
        }
    }
    Some(format!(
        include_str!("cursor_induction.lean"),
        split = format!(include_str!("cursor_pull.lean"), bound = bound).trim_end(),
        header = layout.blocks[header],
        slots = slots.join(", "),
        other = other.join(" "),
        prefix = prefix,
        cycle = cycle,
        extra = extra,
        exit = body.blocks.values().map(size).sum::<usize>() + success,
    ))
}

pub(super) fn prove(program: &Program, layout: &Layout) -> Option<(String, String)> {
    let index = layout.function;
    if !matches!(
        program.signatures[index].params.as_slice(),
        [(_, Ty::SelfRef(_, Some(_)))]
    ) {
        return None;
    }
    let body = &program.bodies[index];
    let repeated = body.repeated_blocks();
    let (header, pull) = repeated.iter().find_map(|&id| {
        body.blocks[id]
            .instructions
            .iter()
            .find_map(|inst| match &inst.op {
                Op::Call(Target::Function(call), ..) => Some((id, call.function)),
                _ => None,
            })
    })?;
    if !matches!(
        program.signatures[pull].result,
        Ty::Result(ResultShape::OptionalByte, _)
    ) || body.callees().any(|(callee, _)| callee != pull)
        || program.bodies[pull].callees().next().is_some()
    {
        return None;
    }
    let cost = fuel(program, pull, &mut Map::new())?;
    let pull = &program.bodies[pull];
    let mut lemmas = include_str!("cursor.lean").to_owned();
    let proof = if let Some(scan) = induction(body, layout, header, &repeated, pull) {
        lemmas.push_str(include_str!("branch_bool.lean"));
        lemmas.push_str(&scan);
        include_str!("cursor_total.lean")
    } else {
        let (limit, _) = pull
            .blocks
            .values()
            .find_map(|block| upper_guard(pull, block))?;
        lemmas.push_str(&bounded(body, &repeated, cost, limit)?);
        "  exact ⟨scanFuel, (boundedScan x0).2⟩\nend Obligations\n"
    };
    Some((lemmas, proof.into()))
}
