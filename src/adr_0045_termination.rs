use crate::{
    data::{
        Binary, BlockId, Body, Exit, Instruction, Local, LocalId, LoopCounter, Op, Signature, Span,
        Target, Ty,
    },
    diagnostic::{Error, Result},
    effects::Definitions,
    syntax::{Expr, Kind, Statement, Stmt},
};
use std::collections::HashMap;

// Lowering allocates the loop head before any block in its body. A
// counter must advance unconditionally and no block may reset it.
pub fn progress(
    body: &[Stmt],
    outer: &HashMap<String, (LocalId, bool)>,
    graph: &mut Body,
    head: BlockId,
    back: BlockId,
    guard: &Expr,
) -> Result<()> {
    for s in body {
        if let Statement::Store(place, Some(direction), value) = &s.kind
            && let Kind::Name(name) = &place.kind
            && let Some(&(counter, _)) = outer.get(name)
            && matches!(
                value.kind,
                Kind::Constant(1.., Ty::Usize | Ty::U32 | Ty::U64)
            )
            && graph
                .blocks
                .iter()
                .filter(|(id, _)| *id >= head)
                .flat_map(|(_, b)| &b.instructions)
                .all(|inst| {
                    inst.dest != counter
                        // A captured counter can change in either direction.
                        // ForgetCounter forces the general proof below.
                        || matches!(inst.op,Op::Binary(op,source,_) if op == *direction && source == counter)
                })
        {
            return Ok(());
        }
    }
    // If the syntactic proof fails, compare the guard's counters at
    // entry and at the edge returning to this same test. A break or
    // return never reaches that edge. Each counter has a finite domain.
    let mut candidates = Vec::new();
    let mut guards = vec![guard];
    while let Some(test) = guards.pop() {
        let mut candidate = |expr: &Expr, increasing: bool| {
            let (name, length) = match &expr.kind {
                Kind::Name(name) => (name, false),
                Kind::Method(base, method, args) if method == "len" && args.is_empty() => {
                    let Kind::Name(name) = &base.kind else { return };
                    (name, true)
                }
                _ => return,
            };
            let Some(&(id, _)) = outer.get(name) else {
                return;
            };
            let ty = graph.locals[id].0;
            let tracked = if length {
                ty.has_stable_length()
            } else {
                ty.is_counter()
            };
            if tracked && !candidates.iter().any(|&(other, _)| id == other) {
                candidates.push((id, increasing));
            }
        };
        match &test.kind {
            Kind::And(a, b) | Kind::Or(a, b) => guards.extend([b.as_ref(), a.as_ref()]),
            Kind::Not(inner) => guards.push(inner.as_ref()),
            Kind::Binary(Binary::Lt | Binary::Le, a, b) => {
                candidate(a, true);
                candidate(b, false);
            }
            Kind::Binary(Binary::Gt | Binary::Ge, a, b) => {
                candidate(a, false);
                candidate(b, true);
            }
            Kind::Binary(Binary::Eq | Binary::Ne, a, b) => {
                // Equality permits approaching a fixed target from either
                // side. Keep the target in each step so only iterations of
                // the same search can compose in the repetition proof.
                candidate(a, false);
                candidate(b, false);
            }
            _ => {}
        }
    }
    if candidates.is_empty() {
        return Err(Error::new(
            guard.span.clone(),
            "cannot prove loop progress on every back edge",
        ));
    }
    let mut snapshots = Vec::new();
    let mut pairs = Vec::new();
    for (id, increasing) in candidates {
        let ty = graph.locals[id].0;
        let prior = if ty.has_stable_length() {
            // The same slot denotes the length on both sides. Reading
            // the view here could bypass a short-circuit guard.
            id
        } else {
            let prior = graph.locals.alloc(Local(ty));
            snapshots.push(Instruction {
                dest: prior,
                op: Op::SnapshotLimit(id),
                site: graph.sites.record(&guard.span),
            });
            prior
        };
        pairs.push(LoopCounter {
            before: prior,
            after: id,
            increasing,
        });
    }
    graph.blocks[head].instructions.splice(..0, snapshots);
    graph.blocks[back].instructions.push(Instruction {
        dest: graph.locals.alloc(Local(Ty::Unit)),
        op: Op::CheckProgress(pairs),
        site: graph.sites.record(&guard.span),
    });
    Ok(())
}

pub struct CursorLoop {
    pub header: Span,
    pub counters: Vec<(usize, String)>,
    pub conflict: Option<Error>,
}

// Only the Some edge of the match after next() or next()? may repeat.
// Walk backwards from fallthrough to exclude writes followed by break or return.
pub fn cursor_loop(
    body: &Body,
    head: BlockId,
    back: BlockId,
    receiver: LocalId,
    held: &crate::adr_0023_mixed_field_borrows::Held,
    aliases: &crate::aliases::Aliases,
    header: &Span,
) -> Result<CursorLoop> {
    let step = match body.blocks[head].exit {
        Exit::Propagate { success, .. } => success,
        _ => head,
    };
    let Exit::Branch { no, .. } = body.blocks[step].exit else {
        unreachable!()
    };
    let mut incoming = HashMap::<_, Vec<_>>::new();
    for (id, block) in body.blocks.iter().filter(|(id, _)| *id > step) {
        for next in block.exit.successors() {
            incoming.entry(next).or_default().push(id);
        }
    }
    let mut pending = vec![back];
    let mut repeating = std::collections::BTreeSet::new();
    while let Some(id) = pending.pop() {
        if repeating.insert(id) {
            pending.extend(incoming.remove(&id).unwrap_or_default());
        }
    }
    if repeating.contains(&no) {
        return Err(Error::new(
            header.clone(),
            "cannot prove cursor progress if None can repeat",
        ));
    }
    let receiver = held.root(receiver);
    let record = body.locals[receiver].0.record().unwrap();
    let mut counters = Vec::new();
    let mut conflict = None;
    for (index, field) in aliases.records.get(record).fields.iter().enumerate() {
        if !field.ty.is_counter() {
            continue;
        }
        let write = repeating
            .iter()
            .flat_map(|&id| &body.blocks[id].instructions)
            .find(|inst| {
                inst.dest == receiver
                    || matches!(
                        inst.op,
                        Op::StoreField(base, i, _) | Op::ForgetField(base, i)
                            if held.root(base) == receiver && i == index
                    )
            });
        if let Some(inst) = write {
            conflict = Some(Error::new(
                body.sites[inst.site].clone(),
                format!(
                    "cannot prove cursor progress, this write can reset `{}`",
                    field.name
                ),
            ));
        } else {
            counters.push((index, field.name.clone()));
        }
    }
    if counters.is_empty() && step == head {
        return Err(conflict.unwrap_or_else(|| {
            Error::new(
                header.clone(),
                "cannot prove cursor progress without an unsigned field",
            )
        }));
    }
    Ok(CursorLoop {
        header: header.clone(),
        counters,
        conflict,
    })
}

// A successful call can witness stream progress even when its result is a
// decoded frame. Compute the guarantee once, with callees before callers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    Unproven,
    OnItem,
    OnSuccess,
}

pub struct StreamReads<'a> {
    defs: &'a Definitions,
    helpers: Vec<Reads>,
}

impl<'a> StreamReads<'a> {
    pub fn new(bodies: &[Body], defs: &'a Definitions, order: &[usize]) -> Self {
        let mut reads = Self {
            defs,
            helpers: vec![Reads::Unproven; bodies.len()],
        };
        for &i in order {
            reads.helpers[i] = reads.guarantee(&bodies[i]);
        }
        reads
    }

    fn request(&self, body: &Body, inst: &Instruction) -> bool {
        let read = body.locals[inst.dest].0 == Ty::READ;
        match &inst.op {
            Op::Call(Target::Function(call), ..) => self.helpers[call.function] == Reads::OnSuccess,
            Op::Read(_) | Op::FileRead(_, None, _) => read,
            Op::Call(Target::Operation { service, slot, .. }, ..) => {
                let service = &self.defs.services[*service];
                let op = &service.operations[*slot];
                (read && !service.callback)
                    || (service.name == "zzAluHostFsInspect"
                        && op.name == "nextTree"
                        && self.defs.aliases.visibility.toolchain(&op.span))
            }
            _ => false,
        }
    }

    // Stop tracing the success edge of a checked read. Its failure can
    // still reach a back edge, for example through a local attempt.
    fn failure_edge(&self, body: &Body, id: BlockId) -> Option<BlockId> {
        let block = &body.blocks[id];
        let (result, failure) = match block.exit {
            Exit::Propagate {
                result, failure, ..
            } => (result, failure),
            Exit::Branch { test, no, .. } => {
                let value = block.instructions.iter().find_map(|inst| match inst.op {
                    Op::IsCase(value, crate::patterns::Case::Ok(None)) if inst.dest == test => {
                        Some(value)
                    }
                    _ => None,
                })?;
                (value, no)
            }
            _ => return None,
        };
        let source = block.instructions.iter().rev().find(|i| i.dest == result)?;
        self.request(body, source).then_some(failure)
    }

    pub fn on_item(&self, method: usize) -> bool {
        self.helpers[method] != Reads::Unproven
    }

    fn guarantee(&self, body: &Body) -> Reads {
        let mut pending = vec![body.entry];
        let mut visited = std::collections::BTreeSet::new();
        let mut found = false;
        let mut guarantee = Reads::OnSuccess;
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let block = &body.blocks[id];
            if let Exit::Return(value) = block.exit {
                let Some(inst) = block
                    .instructions
                    .iter()
                    .rev()
                    .find(|i| Some(i.dest) == value)
                else {
                    return Reads::Unproven;
                };
                // Ok(None) exits a cursor loop. It is still an unchecked
                // success for a caller that repeats on every Ok.
                if let Op::Ok(payload) = inst.op
                    && block
                        .instructions
                        .iter()
                        .rev()
                        .find(|i| i.dest == payload)
                        .is_some_and(|i| matches!(i.op, Op::NoView))
                {
                    guarantee = Reads::OnItem;
                    continue;
                }
                if self.request(body, inst) {
                    found = true;
                } else if !matches!(
                    inst.op,
                    Op::Failure(_) | Op::ScalarError(..) | Op::WrapError(..) | Op::PairError(..)
                ) && !matches!(inst.op, Op::Copy(v) if matches!(body.locals[v].0, Ty::Error(_)))
                {
                    return Reads::Unproven;
                }
                continue;
            }
            if let Some(failure) = self.failure_edge(body, id) {
                found = true;
                if !matches!(block.exit, Exit::Propagate { result, .. } if body.blocks[failure].exit == Exit::Return(Some(result)))
                {
                    pending.push(failure);
                }
            } else {
                pending.extend(block.exit.successors());
            }
        }
        if found { guarantee } else { Reads::Unproven }
    }

    pub fn stream_loop(&self, body: &Body, head: BlockId, span: &Span) -> Result<()> {
        let mut pending = vec![head];
        let mut visited = std::collections::BTreeSet::new();
        let mut found = false;
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let failure = self.failure_edge(body, id);
            found |= failure.is_some();
            for next in body.blocks[id].exit.successors() {
                if failure.is_some_and(|edge| edge != next) {
                    continue;
                }
                if next == head {
                    return Err(Error::new(
                        span.clone(),
                        "expected an unconditional read before repeating the stream loop",
                    ));
                }
                if next > head {
                    pending.push(next);
                }
            }
        }
        if found {
            return Ok(());
        }
        Err(Error::new(
            span.clone(),
            "expected an unconditional read with `?` or a returning error arm in the stream loop",
        ))
    }
}

fn scalar(ty: Ty) -> bool {
    use crate::data::ResultShape;
    matches!(ResultShape::from_value(ty), Some(ResultShape::Scalar(_)))
}

fn scalar_parameters(sig: &Signature) -> bool {
    sig.captures.is_empty()
        && sig.callbacks.is_empty()
        && sig.params.iter().all(|(_, t)| scalar(*t))
        && sig.params.iter().any(|(_, t)| t.is_counter())
}

// A direct tail call becomes a loop only when it can keep the same
// providers and no caller cleanup follows it. The arithmetic checker
// must prove a strict lexicographic decrease before either engine runs.
pub fn tail_calls(index: usize, signature: &Signature, body: &mut Body) {
    if !scalar_parameters(signature) {
        return;
    }
    let params: Vec<_> = body
        .locals
        .iter()
        .take(signature.params.len())
        .map(|(id, l)| (id, l.0))
        .collect();
    for block in body.blocks.values_mut() {
        let Exit::Return(Some(value)) = block.exit else {
            continue;
        };
        let Some(last) = block.instructions.last() else {
            continue;
        };
        let Op::Call(Target::Function(call), args, _) = &last.op else {
            continue;
        };
        if last.dest != value
            || call.function != index
            || !call
                .providers
                .iter()
                .enumerate()
                .all(|(i, p)| matches!(p, crate::effects::Provider::Parameter(n) if *n == i))
        {
            continue;
        }
        let site = last.site;
        let updates: Vec<_> = params.iter().copied().zip(args.iter().copied()).collect();
        block.instructions.pop();
        let mut emit = |dest, op| block.instructions.push(Instruction { dest, op, site });
        let pairs = updates
            .iter()
            .filter_map(|&((id, ty), arg)| ty.is_counter().then_some((id, arg)))
            .collect();
        emit(body.locals.alloc(Local(Ty::Unit)), Op::CheckDecrease(pairs));
        // Snapshot all arguments before changing a parameter. For example,
        // next(n - 1, right, left) swaps the two original argument values.
        let mut saved = Vec::new();
        for ((param, ty), arg) in updates {
            if param != arg {
                let tmp = body.locals.alloc(Local(ty));
                emit(tmp, Op::Copy(arg));
                saved.push((param, tmp));
            }
        }
        for (param, tmp) in saved {
            emit(param, Op::Copy(tmp));
        }
        block.exit = Exit::Jump(body.entry);
    }
}

// A cycle can reuse a frame when every internal edge is a tail
// transfer with the same scalar calling convention. A common ordered
// tuple makes the separate decrease proofs compose around the cycle.
pub fn check_calls(signatures: &[Signature], bodies: &mut [Body]) -> Result<Vec<usize>> {
    use crate::effects::Effect;
    use petgraph::{algo::kosaraju_scc, graph::DiGraph};

    let mut graph = DiGraph::new();
    let nodes: Vec<_> = (0..bodies.len()).map(|i| graph.add_node(i)).collect();
    for (i, body) in bodies.iter().enumerate() {
        for (next, _) in body.callees() {
            graph.add_edge(nodes[i], nodes[next], ());
        }
    }
    let mut order = Vec::with_capacity(nodes.len());
    for component in kosaraju_scc(&graph) {
        order.extend(component.iter().map(|&n| graph[n]));
        if component.len() == 1 && !graph.contains_edge(component[0], component[0]) {
            continue;
        }
        let members: std::collections::BTreeSet<_> = component.iter().map(|&n| graph[n]).collect();
        let first = &signatures[*members.first().unwrap()];
        for &i in members.iter().rev() {
            let sig = &signatures[i];
            let body = &mut bodies[i];
            let reason = if members.len() == 1 {
                Some("return the recursive call directly with a decreasing unsigned argument")
            } else if !body.installations.is_empty()
                || !sig
                    .needs
                    .iter()
                    .all(|effect| matches!(effect, Effect::Stall))
            {
                Some("mutual recursion cannot retain a handler or effect provider")
            } else if !scalar_parameters(sig)
                || !scalar(sig.result)
                || sig.result != first.result
                || !sig
                    .params
                    .iter()
                    .map(|p| p.1)
                    .eq(first.params.iter().map(|p| p.1))
            {
                Some("use matching scalar signatures and a decreasing unsigned argument")
            } else {
                None
            };
            if let Some(reason) = reason {
                let (_, site) = body.callees().find(|(j, _)| members.contains(j)).unwrap();
                return Err(Error::new(
                    site.clone(),
                    format!("recursive calls are unsupported here: {reason}"),
                ));
            }
            for block in body.blocks.values_mut() {
                let len = block.instructions.len();
                for (pos, inst) in block.instructions.iter_mut().enumerate() {
                    if let Op::Comptime(target, _) = inst.op
                        && members.contains(&target)
                    {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "cyclic comptime dependency",
                        ));
                    }
                    let Op::Call(target, args, _) = &mut inst.op else {
                        continue;
                    };
                    let Target::Function(call) = target else {
                        continue;
                    };
                    if !members.contains(&call.function) {
                        continue;
                    }
                    if pos + 1 != len || block.exit != Exit::Return(Some(inst.dest)) {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "recursive calls are unsupported outside tail position, return the call directly after cleanup",
                        ));
                    }
                    let pairs: Vec<_> = body
                        .locals
                        .iter()
                        .zip(args)
                        .filter_map(|((id, local), arg)| local.0.is_counter().then_some((id, *arg)))
                        .collect();
                    *target = Target::Tail(call.function);
                    // Even an identical tuple needs a reachability proof.
                    // Another edge can compute equality without passing
                    // the original parameter slots.
                    let check = Instruction {
                        dest: body.locals.alloc(Local(Ty::Unit)),
                        op: Op::CheckDecrease(pairs),
                        site: inst.site,
                    };
                    block.instructions.insert(pos, check);
                    break;
                }
            }
        }
    }
    Ok(order)
}

pub struct Transfer {
    pub from: usize,
    pub to: usize,
    pub site: Span,
}

// A cycle of nonincreasing calls needs at least one strict edge.
pub fn check_cycles(edges: Vec<Transfer>) -> Result<()> {
    use petgraph::{algo::kosaraju_scc, graph::DiGraph};
    let mut graph = DiGraph::new();
    let mut nodes = HashMap::new();
    for &Transfer { from, to, .. } in &edges {
        let [a, b] = [from, to].map(|i| *nodes.entry(i).or_insert_with(|| graph.add_node(i)));
        graph.add_edge(a, b, ());
    }
    let mut group = HashMap::new();
    for (id, component) in kosaraju_scc(&graph).into_iter().enumerate() {
        for member in component {
            group.insert(graph[member], id);
        }
    }
    let errors = edges
        .into_iter()
        .filter(|edge| group[&edge.from] == group[&edge.to])
        .map(|edge| Error::new(edge.site, crate::arithmetic::DECREASE))
        .collect();
    Error::combine(errors).map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn countdown_checks_each_recursive_edge_and_prevents_underflow() {
        let src = include_str!("../tests/programs/countdown.alu");
        compile(src).unwrap();
        let nested = "fn nested(row: usize, col: usize) -> usize {
            if col > 0 { return nested(row, col - 1); }
            if row > 0 { return nested(row - 1, 5); }
            0
        }";
        compile(nested).unwrap();
        for (src, reason) in [
            (
                include_str!("../tests/programs/repeated-state.alu").to_owned(),
                "recursive calls decrease",
            ),
            (src.replace("n - 1", "n - 0"), "recursive calls decrease"),
            (
                src.replace("n - 1", "n - 2"),
                "subtraction stays nonnegative",
            ),
            (
                src.replace("n - 1", "wrappingAdd(n, 1)"),
                "recursive calls decrease",
            ),
            (
                nested.replace("row - 1, 5", "row, 5"),
                "recursive calls decrease",
            ),
            (
                nested.replace("row, col - 1", "row, col"),
                "recursive calls decrease",
            ),
            (
                "fn f(n: usize) -> usize { if n == 0 { return 0; } f(n - 1) + 1 }".to_owned(),
                "recursive calls are unsupported",
            ),
        ] {
            let e = compile(&src).err().unwrap();
            assert!(e.message.contains(reason), "{e:?} expected {reason}");
        }
    }

    #[test]
    fn termination_cycles_include_resets_in_expression_branches() {
        let s = include_str!("../tests/programs/reset.alu");
        assert!(compile(s).err().unwrap().message.contains("loop progress"));
        compile(&s.replace("i = 0;\n            true", "true")).unwrap();
    }

    #[test]
    fn termination_cycles_require_an_actual_request_in_a_stream_helper() {
        let s = "fn read(b: &mut [u8]) -> Result<usize, ReadError> needs Stdin { Ok(0) }
            fn spin() -> Result<usize, ReadError> needs Stdin, Stall {
                let mut b = [0u8; 1];
                loop { discard read(&mut b)?; }
            }";
        assert!(
            compile(s)
                .err()
                .unwrap()
                .message
                .contains("unconditional read")
        );
        compile(&s.replace("Ok(0)", "Stdin.read(&mut b)")).unwrap();
    }

    #[test]
    fn stream_helpers_must_read_on_every_successful_path() {
        let src = "fn frame(early: Bool) -> Result<Bool, ReadError> needs Stdin {
            if early { return Err(ReadError.TimedOut); }
            let mut b = [0u8; 1];
            let n = Stdin.read(&mut b)?;
            Ok(n == 0)
        }
        fn next(early: Bool) -> Result<Bool, ReadError> needs Stdin { frame(early) }
        fn run(early: Bool) -> Result<Unit, ReadError> needs Stdin, Stall {
            loop { if next(early)? { return Ok(()); } }
        }";
        compile(src).unwrap();
        for bad in [
            src.replace("Err(ReadError.TimedOut)", "Ok(false)"),
            src.replace(
                "Stdin.read(&mut b)?",
                "match Stdin.read(&mut b) { Ok(n) => n, Err(_) => { return Ok(false); }, }",
            ),
            src.replace("frame(early) }", "discard frame(early); Ok(false) }"),
        ] {
            let err = compile(&bad).err().unwrap();
            assert!(err.message.contains("unconditional read"), "{err:?}");
        }
    }

    #[test]
    fn caught_read_failures_cannot_repeat_a_stream_loop() {
        let source = "fn run() -> Unit needs Stdin, Stall {
            let mut b = [0u8; 1];
            loop {
                let read = attempt -> Result<usize, ReadError> { Ok(Stdin.read(&mut b)?) };
                discard move read;
            }
        }";
        let err = compile(source).err().unwrap();
        assert!(err.message.contains("unconditional read"), "{err:?}");
    }

    #[test]
    fn stream_guard_can_exit_but_cannot_skip_input_on_a_back_edge() {
        let src = "fn read(done: Bool) -> Result<usize, ReadError> needs Stdin, Stall {
            let mut b=[0u8;1];
            loop {
                if done { return Ok(0); }
                discard Stdin.read(&mut b)?;
            }
        }";
        compile(src).unwrap();
        let skipped = src
            .replace("if done { return Ok(0); }", "if done {")
            .replace(
                "discard Stdin.read(&mut b)?;",
                "discard Stdin.read(&mut b)?; }",
            );
        let err = compile(&skipped).err().unwrap();
        assert!(err.message.contains("unconditional read"), "{err:?}");
    }

    #[test]
    fn value_cursor_requires_a_named_exclusive_step_even_for_one_pull() {
        let source = "struct Cursor { at: usize }
            impl Cursor { fn next(&mut self) -> Option<u8> { Some(0u8) } }
            fn scan() -> Unit {
                let mut cur = Cursor { at: 0 };
                for byte from cur.next() { break; }
            }";
        compile(source).unwrap();
        for (old, new) in [
            ("cur.next()", "cur"),
            ("cur.next()", "Cursor { at: 0 }.next()"),
            ("&mut self", "&self"),
            ("next", "other"),
        ] {
            let error = compile(&source.replace(old, new)).err().unwrap();
            assert!(error.message.contains("named cursor"), "{error:?}");
        }
        for traversal in [
            "for byte from cur.next() {}",
            "loop { match cur.next() { Some(_) => {}, None => { break; } }; }",
        ] {
            let repeating = source
                .replace("-> Unit", "-> Unit needs Stall")
                .replace("for byte from cur.next() { break; }", traversal);
            let error = compile(&repeating).err().unwrap();
            assert!(error.message.contains("cursor progress"), "{error:?}");
        }
    }

    #[test]
    fn value_cursor_manual_match_cannot_repeat_on_none() {
        let source = include_str!("../tests/programs/value-cursor.alu")
            .replace("None => { break; }", "None => {}");
        let err = compile(&source).err().unwrap();
        assert!(err.message.contains("None can repeat"), "{err:?}");
    }

    #[test]
    fn value_cursor_bytes_outlive_the_input_loan_but_another_pull_needs_it() {
        let src = include_str!("../tests/programs/value-cursor.alu");
        let probe = "fn read() -> Option<u8> {
            let mut buf = [1u8; 3];
            let mut cur = byteIter(&buf[0..3]);
            let first = cur.next();
            buf[0] = 2u8;
            move first
        }";
        let source = format!("{src}\n{probe}");
        compile(&source).unwrap();
        let err = compile(&source.replace("move first", "discard cur.next(); move first"))
            .err()
            .unwrap();
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
    }

    #[test]
    fn loop_progress_rejects_a_stalled_branch_resets_and_underflow() {
        let stalled = include_str!("../tests/programs/loop-stalled.alu");
        let err = compile(stalled).err().unwrap();
        assert_eq!(&stalled[err.span], "i < line.len()");
        assert!(err.message.contains("loop progress"));
        let src = include_str!("../tests/programs/loop-progress.alu");
        for (old, new, reason) in [
            ("i += 2;", "i += 0;", "loop progress"),
            ("i += 1;", "i = 0;", "loop progress"),
            ("end = end - 1;", "end = line.len();", "loop progress"),
            (
                "end = end - 1;",
                "end = end - 2;",
                "subtraction stays nonnegative",
            ),
            (
                "i += 2;",
                "i = 18446744073709551614; i += 2;",
                "sum fits usize",
            ),
        ] {
            let err = compile(&src.replace(old, new))
                .err()
                .unwrap_or_else(|| panic!("accepted {new}"));
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn loop_progress_proves_lexicographic_decrease_and_dynamic_steps() {
        let src = "fn walk(steps: usize) -> usize {
            let mut row = steps;
            let mut col = 2;
            while row > 0 || col > 0 {
                if col > 0 { col = col - 1; }
                else { row = row - 1; col = 2; }
            }
            row
        }";
        compile(src).unwrap();
        let err = compile(&src.replace("row = row - 1", "row = row"))
            .err()
            .unwrap();
        assert!(err.message.contains("loop progress"), "{err:?}");
        let stride = "fn stride(n: usize, step: usize) -> usize {
            let mut i = 0;
            while i < n {
                if step == 0 || step > n - i { break; }
                i += step;
            }
            i
        }";
        compile(stride).unwrap();
        let err = compile(&stride.replace("step == 0 || ", "")).err().unwrap();
        assert!(err.message.contains("loop progress"), "{err:?}");
    }

    #[test]
    fn loop_progress_rejects_exchanging_the_two_guard_values() {
        let cycle = "fn exchange(a: usize, b: usize) -> Unit {
            let mut left = a;
            let mut right = b;
            while left != right {
                let prior = left;
                left = right;
                right = prior;
            }
        }";
        for guard in [
            "left != right",
            "!(right == left)",
            "left < right || right < left",
        ] {
            let source = cycle.replace("left != right", guard);
            let error = compile(&source).err().unwrap();
            assert!(error.message.contains("loop progress"), "{error:?}");
            assert_eq!(&source[error.span], guard);
            compile(&source.replace("right = prior;", "right = left;")).unwrap();
        }
    }

    #[test]
    fn loop_progress_checks_steps_after_the_first_increase() {
        let source = "fn advance(input: usize) -> usize {
            let mut n = input;
            while n > 0 {
                if n == 1 { n = 2; } else { break; }
            }
            n
        }";
        compile(source).unwrap();
        for update in ["n = 1;", "n = 2;"] {
            let cycle = source.replace("break;", update);
            let error = compile(&cycle).err().unwrap();
            assert!(error.message.contains("loop progress"), "{error:?}");
        }
    }

    #[test]
    fn loop_progress_erases_guard_snapshots_before_execution() {
        let src = "fn walk(n: usize) -> usize {
            let mut left = n;
            while left != 0 { left = left - 1; }
            left
        }";
        let checked = crate::compiler::lower_source(src).unwrap();
        let before = &checked.functions[0].body;
        let program = compile(src).unwrap();
        let after = &program.bodies[0];
        let count = |b: &crate::data::Body| {
            b.blocks
                .values()
                .map(|b| b.instructions.len())
                .sum::<usize>()
        };
        assert_eq!(before.locals.len(), after.locals.len() + 2);
        assert_eq!(count(before), count(after) + 2);
        assert_eq!(before.blocks.len(), after.blocks.len());
    }

    #[test]
    fn loop_progress_matches_a_byte_iterator_for_short_escaped_fields() {
        let p = compile(include_str!("../tests/programs/loop-progress.alu")).unwrap();
        for n in 0..=6 {
            for mut word in 0..4usize.pow(n) {
                let mut line = Vec::new();
                for _ in 0..n {
                    line.push(b":\\ \xff"[word % 4]);
                    word /= 4;
                }
                let mut bytes = line.iter().enumerate();
                let mut end = line.iter().rposition(|&b| b != b' ').map_or(0, |i| i + 1);
                while let Some((i, &b)) = bytes.next() {
                    if b == b':' {
                        end = i;
                        break;
                    }
                    if b == b'\\' {
                        bytes.next();
                    }
                }
                let mut out = vec![];
                let code = p.command(
                    &[b"test", &line],
                    &mut std::io::empty(),
                    &mut out,
                    &mut vec![],
                    &mut crate::allocation::System,
                );
                assert_eq!(code, Some(0));
                assert_eq!(out, [&line[..end], b"\n"].concat(), "{line:?}");
            }
        }
    }
}
