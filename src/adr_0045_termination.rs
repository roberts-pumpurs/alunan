use crate::{
    data::{
        Binary, BlockId, Body, Exit, Instruction, Local, LocalId, Op, Signature, Span, Target, Ty,
    },
    diagnostic::{Error, Result},
    effects::Service,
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
            if let Kind::Name(name) = &expr.kind
                && let Some(&(id, true)) = outer.get(name)
                && graph.locals[id].0.is_counter()
                && !candidates.iter().any(|&(other, _)| id == other)
            {
                candidates.push((id, increasing));
            }
        };
        match &test.kind {
            Kind::And(a, b) | Kind::Or(a, b) => guards.extend([b.as_ref(), a.as_ref()]),
            Kind::Binary(Binary::Lt | Binary::Le, a, b) => {
                candidate(a, true);
                candidate(b, false);
            }
            Kind::Binary(Binary::Gt | Binary::Ge, a, b) => {
                candidate(a, false);
                candidate(b, true);
            }
            Kind::Binary(Binary::Ne, a, b) => {
                if matches!(b.kind, Kind::Constant(0, _)) {
                    candidate(a, false);
                }
                if matches!(a.kind, Kind::Constant(0, _)) {
                    candidate(b, false);
                }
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
        let prior = graph.locals.alloc(Local(graph.locals[id].0));
        snapshots.push(Instruction {
            dest: prior,
            op: Op::SnapshotLimit(id),
            span: guard.span.clone(),
        });
        // The shared decrease proof compares the second slot to the
        // first. Reverse an increasing counter instead of computing MAX-i.
        pairs.push(if increasing { (id, prior) } else { (prior, id) });
    }
    graph.blocks[head].instructions.splice(..0, snapshots);
    graph.blocks[back].instructions.push(Instruction {
        dest: graph.locals.alloc(Local(Ty::Unit)),
        op: Op::CheckProgress(pairs),
        span: guard.span.clone(),
    });
    Ok(())
}

pub fn stream_loop(
    body: &Body,
    head: BlockId,
    bodies: &[Body],
    services: &[Service],
    span: &Span,
) -> Result<()> {
    let block = &body.blocks[head];
    if let Exit::Propagate { result, .. } = block.exit
        && body.locals[result].0 == Ty::READ
        && block
            .instructions
            .iter()
            .any(|inst| inst.dest == result && requests_input(&inst.op, bodies, services))
    {
        return Ok(());
    }
    Err(Error::new(
        span.clone(),
        "expected an unconditional read with `?` in the stream loop",
    ))
}

// Follow unconditional calls only after recursive cycles have been rejected.
// A declared permission alone says nothing about whether a helper uses it.
fn requests_input(op: &Op, bodies: &[Body], services: &[Service]) -> bool {
    match op {
        Op::Read(_) => true,
        // A callback can return a constant forever. Sharing the dispatch
        // representation of an operation does not make it an input request.
        Op::Call(Target::Operation { service, .. }, ..) => !services[*service].callback,
        Op::Call(Target::Function(call), ..) => {
            let callee = &bodies[call.function];
            callee.blocks[callee.entry]
                .instructions
                .iter()
                .any(|i| requests_input(&i.op, bodies, services))
        }
        _ => false,
    }
}

// A direct tail call becomes a loop only when it can keep the same
// providers and no caller cleanup follows it. The arithmetic checker
// must prove a strict lexicographic decrease before either engine runs.
pub fn tail_calls(index: usize, signature: &Signature, body: &mut Body) {
    if !signature.captures.is_empty()
        || !signature.callbacks.is_empty()
        || !signature.params.iter().all(|(_, t)| {
            t.is_counter() || matches!(t, Ty::U8 | Ty::Bool | Ty::Int | Ty::Float | Ty::Unit)
        })
        || !signature.params.iter().any(|(_, t)| t.is_counter())
    {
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
        let span = last.span.clone();
        let updates: Vec<_> = params.iter().copied().zip(args.iter().copied()).collect();
        block.instructions.pop();
        let mut emit = |dest, op| {
            block.instructions.push(Instruction {
                dest,
                op,
                span: span.clone(),
            })
        };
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

pub fn check_calls(bodies: &[Body]) -> Result<()> {
    fn visit(i: usize, bodies: &[Body], active: &mut [bool], done: &mut [bool]) -> Result<()> {
        if done[i] {
            return Ok(());
        }
        active[i] = true;
        for (callee, site) in bodies[i].callees() {
            if active[callee] {
                return Err(Error::new(site.clone(), "recursive calls are unsupported"));
            }
            visit(callee, bodies, active, done)?;
        }
        active[i] = false;
        done[i] = true;
        Ok(())
    }
    let mut active = vec![false; bodies.len()];
    let mut done = vec![false; bodies.len()];
    for i in 0..bodies.len() {
        visit(i, bodies, &mut active, &mut done)?;
    }
    Ok(())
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
