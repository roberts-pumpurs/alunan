//! Generate one induction per counting loop. The exit of a nested loop
//! must execute the enclosing increment and restore its header invariant.
use super::{Map, adr_0102_lean::Export, scalar};
use crate::data::{Binary, BlockId, Body, Exit, LocalId, Op, Ty};
use std::fmt::Write;

struct Level {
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

fn levels(body: &Body) -> Option<(Vec<Level>, String)> {
    let blocks = &body.blocks;
    let steps = |id: BlockId| blocks[id].instructions.len() + 1;
    let mut start = body.entry;
    let mut levels = Vec::new();
    let mut search = String::new();
    loop {
        let Exit::Jump(header) = blocks[start].exit else {
            return None;
        };
        let Exit::Branch { yes, no, .. } = blocks[header].exit else {
            return None;
        };
        if levels.is_empty() && !matches!(blocks[no].exit, Exit::Return(_)) {
            return None;
        }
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
        if levels
            .iter()
            .any(|l: &Level| l.header == header || l.counter == counter)
        {
            return None;
        }
        levels.push(Level {
            start,
            header,
            first: yes,
            exit: no,
            step,
            counter,
        });
        if !nested {
            break;
        }
        start = yes;
    }

    Some((levels, search))
}

pub(super) fn prove(body: &Body, export: &Export, params: &[String], bits: u32) -> Option<String> {
    let (levels, search) = levels(body)?;
    let blocks = &body.blocks;
    let steps = |id: BlockId| blocks[id].instructions.len() + 1;
    let advance = |depth: usize| {
        format!(
            include_str!("advance.lean"),
            steps = steps(levels[depth].step),
            depth = depth
        )
    };
    let mut proof = search + &advance(levels.len() - 1);
    let word = format!("2^{bits}");
    let mut assigned = Map::new();
    for (depth, level) in levels.iter().enumerate().rev() {
        // At an inner header the outer counters keep their current values.
        // Generalize the other scalar locals updated across a back edge.
        for block in [level.header, level.first, level.step] {
            for inst in &blocks[block].instructions {
                assigned.insert(export.root_slots[inst.dest], body.locals[inst.dest].0);
            }
        }
        let mut known = Map::new();
        for (n, outer) in levels[..=depth].iter().enumerate() {
            for inst in &blocks[outer.start].instructions {
                known.insert(export.root_slots[inst.dest], None);
            }
            known.insert(export.root_slots[outer.counter], Some(n));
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
        proof = format!(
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
            on_entry = indent(&proof),
            on_exit = indent(&if depth == 0 {
                format!(
                    "apply resume {}\ncbv\napply finish\ncbv <;> (rw [Nat.ble_eq] <;> omega)",
                    steps(level.exit)
                )
            } else {
                advance(depth - 1)
            })
        );
    }
    Some(format!(
        include_str!("../counted.lean"),
        args = params.join(", "),
        proof = indent(&proof)
    ))
}
