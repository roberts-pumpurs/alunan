//! Generate one induction per counting loop. The exit of a nested loop
//! restores the enclosing invariant. A top-level exit can start another loop.
use super::{Map, adr_0102_lean::Export, scalar};
use crate::data::{Binary, BlockId, Body, Exit, LocalId, Op, Ty};
use std::fmt::Write;

struct Level {
    parent: Option<usize>,
    search: String,
    start: BlockId,
    header: BlockId,
    first: BlockId,
    exit: BlockId,
    step: BlockId,
    counter: LocalId,
}

fn indent(text: &str) -> String {
    text.lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn levels(body: &Body) -> Option<Vec<Level>> {
    let blocks = &body.blocks;
    let steps = |id: BlockId| blocks[id].instructions.len() + 1;
    let mut start = body.entry;
    let mut levels = Vec::new();
    let mut parent = None;
    let mut group = 0;
    loop {
        let Exit::Jump(header) = blocks[start].exit else {
            return None;
        };
        let Exit::Branch { yes, no, .. } = blocks[header].exit else {
            return None;
        };
        let mut search = String::new();
        let (step, nested) = match blocks[yes].exit {
            Exit::Jump(target) if target == header => (yes, false),
            Exit::Jump(inner) => {
                let Exit::Branch { no, .. } = blocks[inner].exit else {
                    return None;
                };
                (no, true)
            }
            Exit::Branch { yes: hit, no, .. }
                if matches!(blocks[hit].exit, Exit::Return(_))
                    && blocks[yes]
                        .instructions
                        .iter()
                        .any(|i| matches!(i.op, Op::Index(..))) =>
            {
                search = format!(
                    include_str!("../search.lean"),
                    test = steps(yes),
                    hit = steps(hit)
                );
                (no, false)
            }
            _ => return None,
        };
        if blocks[step].exit != Exit::Jump(header) {
            return None;
        }
        let counter = blocks[step]
            .instructions
            .iter()
            .find_map(|inst| match inst.op {
                Op::Binary(Binary::Add, x, _)
                    if inst.dest == x && body.locals[x].0 == Ty::Usize =>
                {
                    Some(x)
                }
                _ => None,
            })?;
        if levels.iter().any(|l: &Level| l.header == header)
            || levels[group..].iter().any(|l| l.counter == counter)
        {
            return None;
        }
        levels.push(Level {
            parent,
            search,
            start,
            header,
            first: yes,
            exit: no,
            step,
            counter,
        });
        if nested {
            parent = Some(levels.len() - 1);
            start = yes;
        } else {
            start = levels[group].exit;
            if matches!(blocks[start].exit, Exit::Return(_)) {
                return Some(levels);
            }
            group = levels.len();
            parent = None;
        }
    }
}

pub(super) fn prove(body: &Body, export: &Export, params: &[String], bits: u32) -> Option<String> {
    let levels = levels(body)?;
    let blocks = &body.blocks;
    let steps = |id: BlockId| blocks[id].instructions.len() + 1;
    let advance = |depth: usize| {
        format!(
            include_str!("advance.lean"),
            steps = steps(levels[depth].step),
            depth = depth
        )
    };
    let last = levels.iter().rfind(|l| l.parent.is_none())?;
    let mut nested = None;
    let mut proof = format!(
        "apply resume {}\ncbv\napply finish\ncbv <;> (rw [Nat.ble_eq] <;> omega)",
        steps(last.exit)
    );
    let word = format!("2^{bits}");
    let mut assigned = Map::new();
    // A scalar changed by a later loop needs a bound even at the
    // earlier headers. Temporary slots can still hold arbitrary values.
    for level in &levels {
        for block in [level.header, level.first, level.step] {
            for inst in &blocks[block].instructions {
                assigned.insert(export.root_slots[inst.dest], body.locals[inst.dest].0);
            }
        }
    }
    for (depth, level) in levels.iter().enumerate().rev() {
        let group = levels[..=depth].iter().rposition(|l| l.parent.is_none())?;
        let mut known = Map::new();
        for (n, outer) in levels[..=depth].iter().enumerate() {
            if n < group && outer.parent.is_some() {
                continue;
            }
            for inst in &blocks[outer.start].instructions {
                known.insert(export.root_slots[inst.dest], None);
            }
            // Only the counters of currently active loops keep their values.
            if n >= group {
                known.insert(export.root_slots[outer.counter], Some(n));
            }
        }
        let mut slots = Vec::new();
        let mut other = Vec::new();
        let mut intro = String::new();
        let mut invariant = String::new();
        for slot in 0..export.root_slots.iter().count() {
            if let Some(Some(n)) = known.get(&slot) {
                slots.push(format!("some (.scalar .usize i{n})"));
            } else if let Some(&ty) = assigned
                .get(&slot)
                .filter(|_| slot < params.len() || known.contains_key(&slot))
            {
                let (tag, limit) = scalar(ty, &word)?;
                write!(invariant, "∀ k{slot} : Nat, k{slot} < {limit} → ").unwrap();
                write!(intro, " k{slot} valid{slot}").unwrap();
                slots.push(format!("some (.scalar .{tag} k{slot})"));
            } else if let Some(value) = params.get(slot) {
                slots.push(format!("some ({value})"));
            } else {
                other.push(format!("s{slot}"));
                slots.push(format!("s{slot}"));
            }
        }
        let on_entry = nested
            .take()
            .unwrap_or_else(|| level.search.clone() + &advance(depth));
        let on_exit = match level.parent {
            Some(parent) => advance(parent),
            None => std::mem::take(&mut proof),
        };
        let induction = format!(
            include_str!("level.lean"),
            depth = depth,
            bits = bits,
            intro = intro,
            invariant = invariant,
            other = other.join(" "),
            slots = slots.join(", "),
            block = export.root_blocks[level.header],
            start = steps(level.start),
            head = steps(level.header),
            on_entry = indent(&on_entry),
            on_exit = indent(&on_exit)
        );
        if level.parent.is_some() {
            nested = Some(induction);
        } else {
            proof = induction;
        }
    }
    Some(format!(
        include_str!("../counted.lean"),
        args = params.join(", "),
        proof = indent(&proof)
    ))
}
