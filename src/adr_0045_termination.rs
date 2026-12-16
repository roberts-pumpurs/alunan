use crate::{
    data::{
        Binary, BlockId, Body, Exit, Instruction, Local, LocalId, Op, Signature, Span, Target, Ty,
    },
    diagnostic::{Error, Result},
    effects::Service,
    syntax::{Kind, Statement, Stmt},
};
use std::collections::HashMap;

// Lowering allocates the loop head before any block in its body. A
// counter must advance unconditionally and no block may reset it.
pub fn progress(
    body: &[Stmt],
    outer: &HashMap<String, (LocalId, bool)>,
    graph: &Body,
    head: BlockId,
    span: Span,
) -> Result<()> {
    for s in body {
        if let Statement::Increment(place, value) = &s.kind
            && let Kind::Name(name) = &place.kind
            && let Some(&(counter, _)) = outer.get(name)
            && matches!(value.kind, Kind::Constant(1.., Ty::Usize))
            && graph
                .blocks
                .iter()
                .filter(|(id, _)| *id >= head)
                .flat_map(|(_, b)| &b.instructions)
                .all(|inst| {
                    inst.dest != counter
                        || matches!(inst.op,Op::Binary(Binary::Add,source,_) if source == counter)
                        || matches!(inst.op, Op::ForgetCounter)
                })
        {
            return Ok(());
        }
    }
    Err(Error::new(
        span,
        "cannot prove loop progress on every back edge",
    ))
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
        || !signature
            .params
            .iter()
            .all(|(_, t)| matches!(t, Ty::Usize | Ty::U8 | Ty::Bool | Ty::Int | Ty::Unit))
        || !signature.params.iter().any(|(_, t)| *t == Ty::Usize)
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
            .filter_map(|&((id, ty), arg)| (ty == Ty::Usize).then_some((id, arg)))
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
}
