//! Generate one induction per counting loop. The exit of a nested loop
//! restores the enclosing invariant. A top-level exit can start another loop.
use super::{
    Map,
    adr_0102_lean::{Export, Layout},
    scalar,
};
use crate::{
    compiler::Program,
    data::{Binary, BlockId, Body, Exit, LocalId, Op, Target, Ty},
};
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

fn levels(body: &Body, exit: &ExitProof) -> Option<Vec<Level>> {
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
                    hit = indent(&exit.after(steps(hit)))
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

struct Invocation {
    function: usize,
    params: Vec<String>,
    callers: Vec<String>,
}

struct ExitProof {
    steps: usize,
    proof: String,
}

impl ExitProof {
    fn after(&self, steps: usize) -> String {
        format!("apply resume {}\ncbv\n{}", self.steps + steps, self.proof)
    }
}

pub(super) fn prove(
    program: &Program,
    export: &Export,
    args: &[String],
    bits: u32,
) -> Option<String> {
    let root = Invocation {
        function: 0,
        params: args.to_owned(),
        callers: Vec::new(),
    };
    let finish = ExitProof {
        steps: 0,
        proof: "apply finish\ncbv <;> (rw [Nat.ble_eq] <;> first | omega | split <;> omega)".into(),
    };
    let proof = root.prove(program, export, bits, &finish)?;
    Some(format!(
        include_str!("../counted.lean"),
        args = args.join(", "),
        proof = indent(&proof)
    ))
}

impl Invocation {
    fn prove(
        &self,
        program: &Program,
        export: &Export,
        bits: u32,
        exit: &ExitProof,
    ) -> Option<String> {
        let layout = export.layouts.get(self.function)?;
        let body = &program.bodies[layout.function];
        let entry = &body.blocks[body.entry];
        if !matches!(entry.exit, Exit::Return(_)) {
            return induction(self, body, layout, bits, exit);
        }

        // Calls form a straight-line prefix. Give each later call a lemma
        // over all bounded scalar results returned to the caller so far.
        let code = &entry.instructions;
        let n = code
            .iter()
            .take_while(|i| matches!(i.op, Op::Call(..)))
            .count();
        if self.callers.len() + 1 >= export.layouts.len()
            || n == 0
            || code[n..].iter().any(|i| matches!(i.op, Op::Call(..)))
        {
            return None;
        }
        let mut values = vec![None; layout.slots.iter().count()];
        for (slot, value) in values.iter_mut().zip(&self.params) {
            *slot = Some(value.clone());
        }
        let mut intro = String::new();
        let mut bounds = String::new();
        let mut proofs = Vec::new();
        let word = format!("2^{bits}");
        let exit = ExitProof {
            steps: exit.steps + (code.len() - n) + 1,
            proof: exit.proof.clone(),
        };
        for (index, inst) in code[..n].iter().enumerate() {
            let Op::Call(Target::Function(call), operands, _) = &inst.op else {
                return None;
            };
            let function = export
                .layouts
                .iter()
                .position(|l| l.function == call.function)?;
            // Avoid expanding a tree of repeated calls into the generated
            // proof. A series can invoke loops directly, or follow wrappers
            // with a single call per frame.
            let callee = &program.bodies[call.function];
            if n > 1 && matches!(callee.blocks[callee.entry].exit, Exit::Return(_)) {
                return None;
            }
            let params = operands
                .iter()
                .map(|&x| values[layout.slots[x]].clone())
                .collect::<Option<_>>()?;
            let slots = values
                .iter()
                .map(|s| {
                    s.as_ref()
                        .map_or_else(|| "none".into(), |v| format!("some ({v})"))
                })
                .collect::<Vec<_>>()
                .join(", ");
            let dest = layout.slots[inst.dest];
            let caller = self.function;
            let mut callers = self.callers.clone();
            callers.insert(
                0,
                format!("⟨⟨{caller}, 0, {}, [{slots}]⟩, {dest}, none⟩", index + 1),
            );
            let child = Invocation {
                function,
                params,
                callers,
            };
            let next = if index + 1 == n {
                &exit
            } else {
                &ExitProof {
                    steps: 0,
                    proof: format!("apply call{} <;> omega", index + 1),
                }
            };
            let proof = child.prove(program, export, bits, next)?;
            let start = format!("apply resume 1\ncbv\n{proof}");
            proofs.push(if index == 0 {
                start
            } else {
                format!(
                    include_str!("call.lean"),
                    index = index,
                    bounds = bounds.trim_end(),
                    caller = caller,
                    slots = slots,
                    callers = self.callers.join(", "),
                    intro = intro,
                    proof = indent(&start)
                )
            });
            if index + 1 < n {
                let (tag, limit) = scalar(body.locals[inst.dest].0, &word)?;
                write!(bounds, "∀ r{index} : Nat, r{index} < {limit} → ").unwrap();
                write!(intro, " r{index} validResult{index}").unwrap();
                values[dest] = Some(format!(".scalar .{tag} r{index}"));
            }
        }
        proofs.reverse();
        Some(proofs.join("\n"))
    }
}

fn induction(
    call: &Invocation,
    body: &Body,
    layout: &Layout,
    bits: u32,
    exit: &ExitProof,
) -> Option<String> {
    let levels = levels(body, exit)?;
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
    let mut proof = exit.after(steps(last.exit));
    let word = format!("2^{bits}");
    let mut assigned = Map::new();
    // A scalar changed by a later loop needs a bound even at the
    // earlier headers. Temporary slots can still hold arbitrary values.
    for level in &levels {
        for block in [level.header, level.first, level.step] {
            for inst in &blocks[block].instructions {
                assigned.insert(layout.slots[inst.dest], body.locals[inst.dest].0);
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
                known.insert(layout.slots[inst.dest], None);
            }
            // Only the counters of currently active loops keep their values.
            if n >= group {
                known.insert(layout.slots[outer.counter], Some(n));
            }
        }
        let mut slots = Vec::new();
        let mut other = Vec::new();
        let mut intro = String::new();
        let mut invariant = String::new();
        for slot in 0..layout.slots.iter().count() {
            if let Some(Some(n)) = known.get(&slot) {
                slots.push(format!("some (.scalar .usize i{n})"));
            } else if let Some(&ty) = assigned
                .get(&slot)
                .filter(|_| slot < call.params.len() || known.contains_key(&slot))
            {
                let (tag, limit) = scalar(ty, &word)?;
                write!(invariant, "∀ k{slot} : Nat, k{slot} < {limit} → ").unwrap();
                write!(intro, " k{slot} valid{slot}").unwrap();
                slots.push(format!("some (.scalar .{tag} k{slot})"));
            } else if let Some(value) = call.params.get(slot) {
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
            function = call.function,
            callers = call.callers.join(", "),
            block = layout.blocks[level.header],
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
    Some(proof)
}
