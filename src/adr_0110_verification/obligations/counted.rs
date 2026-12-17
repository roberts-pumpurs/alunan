//! Generate one induction per counting loop. The exit of a nested loop
//! restores the enclosing invariant. A top-level exit can start another loop.
use super::{
    Map,
    adr_0102_lean::{Export, Layout},
    scalar,
};
use crate::{
    adr_0042_reusable_indices::reverse,
    compiler::Program,
    data::{Binary, Block, BlockId, Body, Exit, LocalId, Op, Target, Ty},
};
use std::{collections::BTreeSet, fmt::Write};

struct Level {
    parent: Option<usize>,
    search: String,
    reverse_input: Option<LocalId>,
    start: BlockId,
    header: BlockId,
    first: BlockId,
    exit: BlockId,
    step: BlockId,
    counter: LocalId,
    measure: Measure,
}

enum Measure {
    Increasing,
    Descending,
    Distance { target: LocalId, arms: [BlockId; 2] },
}

fn indent(text: &str) -> String {
    text.lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn levels(body: &Body, mut start: BlockId, exit: &ExitProof) -> Option<Vec<Level>> {
    let blocks = &body.blocks;
    let steps = |id: BlockId| blocks[id].instructions.len() + 1;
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
        let mut reverse_input = None;
        let (step, nested, arms) = match blocks[yes].exit {
            Exit::Jump(target) if target == header => (yes, false, None),
            Exit::Jump(inner) => {
                let Exit::Branch { no, .. } = blocks[inner].exit else {
                    return None;
                };
                (no, true, None)
            }
            Exit::Branch { yes: hit, no, .. } if matches!(blocks[hit].exit, Exit::Return(_)) => {
                let input = blocks[yes].instructions.iter().find_map(|i| match i.op {
                    Op::Index(data, _) => Some(data),
                    _ => None,
                })?;
                // A reverse scan decrements before the read. The miss
                // block then jumps straight back to the header.
                if blocks[no].instructions.is_empty() {
                    reverse_input = Some(input);
                }
                search = format!(
                    include_str!("../search.lean"),
                    test = steps(yes),
                    update = if reverse_input.is_some() {
                        include_str!("update.lean")
                    } else {
                        ""
                    },
                    hit = indent(&exit.after(steps(hit)))
                );
                (no, false, None)
            }
            Exit::Branch { yes, no, .. } => {
                let Exit::Jump(join) = blocks[yes].exit else {
                    return None;
                };
                if blocks[no].exit != Exit::Jump(join) {
                    return None;
                }
                (join, false, Some([yes, no]))
            }
            _ => return None,
        };
        if blocks[step].exit != Exit::Jump(header) {
            return None;
        }
        let update = match arms {
            Some([arm, _]) => arm,
            None if reverse_input.is_some() => yes,
            None => step,
        };
        let (counter, direction) =
            blocks[update]
                .instructions
                .iter()
                .find_map(|inst| match inst.op {
                    Op::Binary(op @ (Binary::Add | Binary::Sub), x, _)
                        if inst.dest == x && body.locals[x].0 == Ty::Usize =>
                    {
                        Some((x, op))
                    }
                    _ => None,
                })?;
        let measure = match arms {
            Some(arms) => {
                let Op::Binary(Binary::Ne, _, target) = blocks[header].instructions.last()?.op
                else {
                    return None;
                };
                Measure::Distance { target, arms }
            }
            None if direction == Binary::Sub => Measure::Descending,
            None => Measure::Increasing,
        };
        if levels.iter().any(|l: &Level| l.header == header)
            || levels[group..].iter().any(|l| l.counter == counter)
        {
            return None;
        }
        levels.push(Level {
            parent,
            search,
            reverse_input,
            start,
            header,
            first: yes,
            exit: no,
            step,
            counter,
            measure,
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
        proof: include_str!("finish.lean").trim_end().into(),
    };
    let proof = root.prove(program, export, bits, &finish)?;
    Some(format!(
        include_str!("../counted.lean"),
        args = args.join(", "),
        proof = indent(&proof)
    ))
}

fn sum_induction(
    call: &Invocation,
    body: &Body,
    layout: &Layout,
    start: BlockId,
    bits: u32,
    exit: &ExitProof,
) -> Option<String> {
    let entry = &body.blocks[start];
    let Exit::Jump(header) = entry.exit else {
        return None;
    };
    let repeated = body.repeated_blocks();
    if !repeated.contains(&header) {
        return None;
    }
    let initialized = entry
        .instructions
        .iter()
        .map(|i| i.dest)
        .collect::<BTreeSet<_>>();
    let mut counters = BTreeSet::new();
    let mut resets = BTreeSet::new();
    for block in repeated {
        for inst in &body.blocks[block].instructions {
            let x = inst.dest;
            if body.locals[x].0 != Ty::Usize || !initialized.contains(&x) {
                continue;
            }
            let slot = layout.slots[x];
            match inst.op {
                Op::Binary(Binary::Add | Binary::Sub, y, _) if y == x => {}
                Op::Copy(_) | Op::Constant(_) => {
                    resets.insert(slot);
                }
                _ => return None,
            }
            counters.insert(slot);
        }
    }
    if counters.len() < 2 {
        return None;
    }
    let mut slots = Vec::new();
    let mut other = Vec::new();
    let mut names = Vec::new();
    let mut bounds = String::new();
    let mut intro = String::new();
    for slot in 0..layout.slots.iter().count() {
        if counters.contains(&slot) {
            names.push(format!("i{slot}"));
            write!(bounds, " i{slot} < 2^{bits} →").unwrap();
            write!(intro, " h{slot}").unwrap();
            slots.push(format!("some (.scalar .usize i{slot})"));
        } else if let Some(arg) = call.params.get(slot) {
            slots.push(format!("some ({arg})"));
        } else {
            other.push(format!("s{slot}"));
            slots.push(format!("s{slot}"));
        }
    }
    // Put resettable words last. One unit of a higher word outweighs
    // every possible suffix. Lean checks the order on each back edge.
    let rank = if resets.is_empty() {
        names.join(" + ")
    } else {
        counters
            .difference(&resets)
            .chain(&resets)
            .map(|slot| format!("i{slot}"))
            .reduce(|high, low| format!("({high} * 2^{bits} + {low})"))?
    };
    // One traversal to a return or back edge visits each instruction
    // and exit at most once. Lean must still close every resulting goal.
    let steps = body
        .blocks
        .values()
        .map(|b| b.instructions.len() + 1)
        .sum::<usize>();
    Some(format!(
        include_str!("sum.lean"),
        names = names.join(" "),
        rank = rank,
        bounds = bounds,
        intro = intro,
        slots = slots.join(", "),
        other = other.join(" "),
        header = layout.blocks[header],
        steps = steps,
        start = entry.instructions.len() + 1,
        function = call.function,
        callers = call.callers.join(", "),
        on_exit = indent(&indent(&exit.after(0))),
    ))
}

// Check arithmetic and reads in execution order before using the block's exit.
fn window_block(block: &Block) -> String {
    let mut proof = format!("apply resume {}\ncbv\n", block.instructions.len() + 1);
    for inst in &block.instructions {
        match inst.op {
            Op::Binary(Binary::Add | Binary::Sub, ..) => {
                proof.push_str(include_str!("update.lean"))
            }
            Op::Index(..) => proof.push_str(include_str!("window_read.lean")),
            _ => {}
        }
    }
    proof
}

// A decision depends on the next decision down each arm. Follow jumps
// without losing parallel edges, then prove dependencies first. A cycle
// inside the update would need another induction.
fn window_joins(
    body: &Body,
    start: BlockId,
    inner: BlockId,
    check: BlockId,
) -> Option<Vec<BlockId>> {
    use petgraph::{algo::toposort, graph::DiGraph};

    let mut decisions = DiGraph::new();
    let mut nodes = Map::new();
    let mut pending = vec![(start, None)];
    while let Some((mut id, parent)) = pending.pop() {
        let mut path = BTreeSet::new();
        while id != inner && id != check {
            match body.blocks[id].exit {
                Exit::Jump(next) => {
                    if !path.insert(id) {
                        return None;
                    }
                    id = next;
                }
                Exit::Branch { yes, no, .. } => {
                    let node = *nodes.entry(id).or_insert_with(|| {
                        let node = decisions.add_node(id);
                        pending.extend([(yes, Some(node)), (no, Some(node))]);
                        node
                    });
                    if let Some(parent) = parent {
                        decisions.add_edge(node, parent, ());
                    }
                    break;
                }
                Exit::Return(_) => break,
                _ => return None,
            }
        }
    }
    Some(
        toposort(&decisions, None)
            .ok()?
            .into_iter()
            .filter(|&node| decisions.edges(node).count() > 1)
            .map(|node| decisions[node])
            .collect(),
    )
}

fn window_update(
    body: &Body,
    mut id: BlockId,
    inner: BlockId,
    exit: &ExitProof,
    joins: &Map<BlockId, usize>,
) -> Option<String> {
    let mut proof = String::new();
    while id != inner {
        if let Some(block) = joins.get(&id) {
            writeln!(
                proof,
                "apply join{block} <;> ((try simp only [Nat.add_eq, Nat.sub_eq]); omega)"
            )
            .unwrap();
            return Some(proof);
        }
        let block = &body.blocks[id];
        match block.exit {
            Exit::Return(_) => {
                proof.push_str(&exit.after(block.instructions.len() + 1));
                return Some(proof);
            }
            Exit::Jump(next) => {
                proof.push_str(&window_block(block));
                id = next;
            }
            Exit::Branch { .. } => {
                let (decision, yes, no) = comparison(block)?;
                proof.push_str(&window_block(block));
                proof.push_str(&decision);
                for (outcome, target) in [("true", yes), ("false", no)] {
                    let arm = window_update(body, target, inner, exit, joins)?;
                    writeln!(proof, "case {outcome} =>\n{}", indent(&arm)).unwrap();
                }
                return Some(proof);
            }
            _ => return None,
        }
    }
    proof.push_str(&format!(include_str!("progress.lean"), depth = 1));
    Some(proof)
}

fn window_induction(
    call: &Invocation,
    body: &Body,
    layout: &Layout,
    start: BlockId,
    bits: u32,
    exit: &ExitProof,
) -> Option<String> {
    let blocks = &body.blocks;
    let steps = |id: BlockId| blocks[id].instructions.len() + 1;
    let branch = |id: BlockId, op| {
        let Exit::Branch { test, yes, no } = blocks[id].exit else {
            return None;
        };
        let last = blocks[id].instructions.last()?;
        let Op::Binary(cmp, lhs, rhs) = last.op else {
            return None;
        };
        if last.dest != test {
            return None;
        }
        // Order the operands for the requested comparison. Lean
        // executes the operands in their original order.
        if cmp == op {
            Some((yes, no, lhs, rhs))
        } else if cmp == reverse(op) {
            Some((yes, no, rhs, lhs))
        } else {
            None
        }
    };
    let Exit::Jump(outer) = blocks[start].exit else {
        return None;
    };
    let (reset, exhausted, offset, _) = branch(outer, Binary::Le)?;
    let Exit::Jump(inner) = blocks[reset].exit else {
        return None;
    };
    let (compare, check, counter, length) = branch(inner, Binary::Lt)?;
    let (next_byte, mismatch, _, _) = branch(compare, Binary::Eq)?;
    let (hit, next_window, _, _) = branch(check, Binary::Eq)?;
    if check != mismatch
        || blocks[next_window].exit != Exit::Jump(outer)
        || ![exhausted, hit]
            .iter()
            .all(|&id| matches!(blocks[id].exit, Exit::Return(_)))
    {
        return None;
    }

    // Read both counters from their guards. An update can have
    // different increments on different paths, or return without one.
    let operand =
        |header: BlockId, local| blocks[header].instructions.iter().find(|i| i.dest == local);
    let Op::Copy(offset) = operand(outer, offset)?.op else {
        return None;
    };
    let Op::Copy(index) = operand(inner, counter)?.op else {
        return None;
    };
    let Op::Len(input) = operand(inner, length)?.op else {
        return None;
    };
    let offset = layout.slots[offset];
    let index = layout.slots[index];
    let bytes = call.params.get(layout.slots[input])?;

    // Each header keeps only the inputs and active counters. Lean checks
    // both the initialization and the update against these same slots.
    let frame = |counters: &[(usize, &str)]| {
        let mut slots = Vec::new();
        let mut other = Vec::new();
        for slot in 0..layout.slots.iter().count() {
            if let Some((_, name)) = counters.iter().find(|(x, _)| *x == slot) {
                slots.push(format!("some (.scalar .usize {name})"));
            } else if let Some(arg) = call.params.get(slot) {
                slots.push(format!("some ({arg})"));
            } else {
                other.push(format!("s{slot}"));
                slots.push(format!("s{slot}"));
            }
        }
        (slots.join(", "), other.join(" "))
    };
    let level = |start, header, counters: &[(usize, &str)], branches: String| {
        let depth = counters.len() - 1;
        let (slots, other) = frame(counters);
        let (invariant, intro) = if header == inner {
            (
                format!(
                    "(match ({bytes} : Value) with | .bytes xs => i1 ≤ xs.length | _ => False) → "
                ),
                " within",
            )
        } else {
            (String::new(), "")
        };
        format!(
            include_str!("level.lean"),
            induction = "increasing",
            branches = branches.trim_end(),
            depth = depth,
            bits = bits,
            intro = intro,
            invariant = invariant,
            other = other,
            slots = slots,
            function = call.function,
            callers = call.callers.join(", "),
            block = layout.blocks[header],
            start = steps(start),
            head = steps(header),
        )
    };
    let (slots, other) = frame(&[(offset, "i0"), (index, "j")]);
    let join = |id, proof: &str| {
        format!(
            include_str!("window_join.lean"),
            block = layout.blocks[id],
            bytes = bytes,
            other = other,
            slots = slots,
            function = call.function,
            callers = call.callers.join(", "),
            proof = indent(proof),
        )
    };
    let advance =
        window_block(&blocks[next_window]) + &format!(include_str!("progress.lean"), depth = 0);
    let complete = format!(
        include_str!("window_check.lean"),
        check = steps(check),
        next_window = indent(&advance),
        hit = indent(&exit.after(steps(hit))),
    );
    let mut joins = Map::from([(check, layout.blocks[check])]);
    let mut update = String::new();
    for id in window_joins(body, next_byte, inner, check)? {
        let proof = window_update(body, id, inner, exit, &joins)?;
        update.push_str(&join(id, &proof));
        joins.insert(id, layout.blocks[id]);
    }
    update.push_str(&window_update(body, next_byte, inner, exit, &joins)?);
    let scan = format!(
        include_str!("window_bytes.lean"),
        check = join(check, &complete).trim_end(),
        block = layout.blocks[check],
        compare = indent(&window_block(&blocks[compare])),
        next_byte = indent(&indent(&update)),
    );
    let guard = format!(
        include_str!("window_guard.lean"),
        exhausted = indent(&exit.after(steps(exhausted))),
        inner = indent(&level(reset, inner, &[(offset, "i0"), (index, "i1")], scan)),
    );
    Some(level(start, outer, &[(offset, "i0")], guard))
}

// Remove the machine's test of the encoded Boolean before splitting
// on the operands. For !=, equality selects the false successor.
fn comparison(block: &Block) -> Option<(String, BlockId, BlockId)> {
    let Exit::Branch { test, yes, no } = block.exit else {
        return None;
    };
    let check = block.instructions.last()?;
    if check.dest != test {
        return None;
    }
    let (cmp, yes, no) = match check.op {
        Op::Binary(Binary::Eq, ..) => ("Nat.beq", yes, no),
        Op::Binary(Binary::Ne, ..) => ("Nat.beq", no, yes),
        Op::Binary(Binary::Lt | Binary::Le | Binary::Gt | Binary::Ge, ..) => ("Nat.ble", yes, no),
        _ => return None,
    };
    Some((format!(include_str!("decision.lean"), cmp = cmp), yes, no))
}

fn entry_guards(body: &Body, exit: &ExitProof) -> Option<(BlockId, String)> {
    let blocks = &body.blocks;
    let mut start = body.entry;
    let mut proof = String::new();
    let mut seen = BTreeSet::new();
    while !matches!(blocks[start].exit, Exit::Jump(_)) {
        if !seen.insert(start) {
            return None;
        }
        let (decision, yes, no) = comparison(&blocks[start])?;
        let (outcome, early, next) = match (&blocks[yes].exit, &blocks[no].exit) {
            (Exit::Return(_), _) => ("true", yes, no),
            (_, Exit::Return(_)) => ("false", no, yes),
            _ => return None,
        };
        write!(
            proof,
            include_str!("entry.lean"),
            steps = blocks[start].instructions.len() + 1,
            decision = decision.trim_end(),
            outcome = outcome,
            early = blocks[early].instructions.len() + 1 + exit.steps,
            on_exit = indent(&exit.proof),
        )
        .unwrap();
        start = next;
    }
    Some((start, proof))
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
        if let Some(proof) = self.calls(program, export, bits, body.entry, exit) {
            return Some(proof);
        }
        let (start, prefix) = entry_guards(body, exit)?;
        let loops = induction(self, body, layout, start, bits, exit)
            .or_else(|| window_induction(self, body, layout, start, bits, exit))
            .or_else(|| sum_induction(self, body, layout, start, bits, exit))?;
        Some(prefix + &loops)
    }

    // Execute the instructions after the calls, then resume the caller
    // or prove the selected branch from its actual first instruction.
    fn continuation(
        &self,
        program: &Program,
        export: &Export,
        bits: u32,
        id: BlockId,
        calls: usize,
        exit: &ExitProof,
    ) -> Option<(String, ExitProof)> {
        let layout = &export.layouts[self.function];
        let body = &program.bodies[layout.function];
        let entry = &body.blocks[id];
        let code = &entry.instructions;
        let mut arms = String::new();
        let tail = code.len() - calls + 1;
        let exit = match entry.exit {
            Exit::Return(_) => ExitProof {
                steps: exit.steps + tail,
                proof: exit.proof.clone(),
            },
            Exit::Branch { .. } if id == body.entry => {
                let (mut proof, yes, no) = comparison(entry)?;
                for (outcome, target) in [("true", yes), ("false", no)] {
                    let arm = &body.blocks[target];
                    if !matches!(arm.exit, Exit::Return(_)) {
                        return None;
                    }
                    let action = if arm
                        .instructions
                        .iter()
                        .any(|i| matches!(i.op, Op::Call(..)))
                    {
                        let lemma = self.calls(program, export, bits, target, exit)?;
                        writeln!(arms, "{lemma}").unwrap();
                        format!("apply arm{}", layout.blocks[target])
                    } else {
                        exit.after(arm.instructions.len() + 1)
                    };
                    write!(proof, "\ncase {outcome} =>\n{}", indent(&action)).unwrap();
                }
                ExitProof { steps: tail, proof }
            }
            _ => return None,
        };
        Some((arms, exit))
    }

    fn calls(
        &self,
        program: &Program,
        export: &Export,
        bits: u32,
        id: BlockId,
        exit: &ExitProof,
    ) -> Option<String> {
        let layout = &export.layouts[self.function];
        let body = &program.bodies[layout.function];
        let block = layout.blocks[id];
        let caller = self.function;
        let entry = &body.blocks[id];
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
        // An arm can start with arbitrary temporary slots. Its arguments
        // must come from the original parameters or earlier calls in this arm.
        let temps = (self.params.len()..values.len())
            .map(|slot| format!("t{block}_{slot}"))
            .collect::<Vec<_>>();
        let render = |values: &[Option<String>]| {
            values
                .iter()
                .enumerate()
                .map(|(slot, value)| match value {
                    Some(v) => format!("some ({v})"),
                    None if id == body.entry => "none".into(),
                    None => temps[slot - self.params.len()].clone(),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let initial = (id != body.entry).then(|| render(&values));
        let mut intro = String::new();
        let mut bounds = String::new();
        let mut proofs = Vec::new();
        let word = format!("2^{bits}");
        let (arms, exit) = self.continuation(program, export, bits, id, n, exit)?;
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
            if (n > 1 || id != body.entry || !matches!(entry.exit, Exit::Return(_)))
                && !matches!(callee.blocks[callee.entry].exit, Exit::Jump(_))
            {
                return None;
            }
            let params = operands
                .iter()
                .map(|&x| values[layout.slots[x]].clone())
                .collect::<Option<_>>()?;
            let slots = render(&values);
            let dest = layout.slots[inst.dest];
            let mut callers = self.callers.clone();
            callers.insert(
                0,
                format!(
                    "⟨⟨{caller}, {block}, {}, [{slots}]⟩, {dest}, none⟩",
                    index + 1
                ),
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
                    block = block,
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
        let proof = arms + &proofs.join("\n");
        let Some(initial) = initial else {
            return Some(proof);
        };
        Some(format!(
            include_str!("arm.lean"),
            block = block,
            caller = caller,
            temps = temps.join(" "),
            slots = initial,
            callers = self.callers.join(", "),
            proof = indent(&proof)
        ))
    }
}

fn induction(
    call: &Invocation,
    body: &Body,
    layout: &Layout,
    start: BlockId,
    bits: u32,
    exit: &ExitProof,
) -> Option<String> {
    let levels = levels(body, start, exit)?;
    let blocks = &body.blocks;
    let steps = |id: BlockId| blocks[id].instructions.len() + 1;
    let advance = |depth: usize| {
        format!(
            include_str!("advance.lean"),
            steps = steps(levels[depth].step),
            update = if levels[depth].reverse_input.is_some() {
                ""
            } else {
                include_str!("update.lean")
            },
            progress = format_args!(include_str!("progress.lean"), depth = depth)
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
        let arms = match &level.measure {
            Measure::Distance { arms, .. } => arms.as_slice(),
            _ => &[],
        };
        for block in [level.header, level.first, level.step]
            .into_iter()
            .chain(arms.iter().copied())
        {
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
        if let Some(input) = level.reverse_input {
            let bytes = call.params.get(layout.slots[input])?;
            write!(
                invariant,
                "(match ({bytes} : Value) with | .bytes xs => i{depth} ≤ xs.length | _ => False) → "
            )
            .unwrap();
            write!(intro, " inside{depth}").unwrap();
        }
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
        let on_exit = indent(&match level.parent {
            Some(parent) => advance(parent),
            None => std::mem::take(&mut proof),
        });
        let (induction, branches) = match level.measure {
            Measure::Distance {
                target,
                arms: [yes, no],
            } => {
                let target = call.params.get(layout.slots[target])?;
                let branches = format!(
                    include_str!("seek.lean"),
                    depth = depth,
                    on_exit = on_exit,
                    test = steps(level.first),
                    yes = steps(yes) + steps(level.step),
                    no = steps(no) + steps(level.step),
                    update = indent(&indent(include_str!("update.lean"))),
                );
                (format!("approaching ({target}) rfl"), branches)
            }
            Measure::Increasing | Measure::Descending => {
                let on_entry = nested
                    .take()
                    .unwrap_or_else(|| level.search.clone() + &advance(depth));
                let branches = format!(
                    include_str!("guard.lean"),
                    depth = depth,
                    on_exit = on_exit,
                    on_entry = indent(&on_entry),
                );
                let induction = if matches!(level.measure, Measure::Descending) {
                    "descending"
                } else {
                    "increasing"
                };
                (induction.to_owned(), branches)
            }
        };
        let induction = format!(
            include_str!("level.lean"),
            induction = induction,
            branches = branches.trim_end(),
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
        );
        if level.parent.is_some() {
            nested = Some(induction);
        } else {
            proof = induction;
        }
    }
    Some(proof)
}
