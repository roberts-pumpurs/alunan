use crate::{
    data::{Binary, BlockId, Body, Exit, LocalId, Op, Span, Target, Ty},
    diagnostic::{Error, Result},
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
        if let Statement::Increment(name, value) = &s.kind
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

pub fn stream_loop(body: &Body, head: BlockId, bodies: &[Body], span: &Span) -> Result<()> {
    let block = &body.blocks[head];
    if let Exit::Propagate { result, .. } = block.exit
        && body.locals[result].0 == Ty::READ
        && block
            .instructions
            .iter()
            .any(|inst| inst.dest == result && requests_input(&inst.op, bodies))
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
fn requests_input(op: &Op, bodies: &[Body]) -> bool {
    match op {
        Op::Read(_) | Op::Call(Target::Operation { .. }, ..) => true,
        Op::Call(Target::Function(call), ..) => {
            let callee = &bodies[call.function];
            callee.blocks[callee.entry]
                .instructions
                .iter()
                .any(|i| requests_input(&i.op, bodies))
        }
        _ => false,
    }
}

pub fn check_calls(bodies: &[Body]) -> Result<()> {
    fn visit(i: usize, bodies: &[Body], active: &mut [bool], done: &mut [bool]) -> Result<()> {
        if done[i] {
            return Ok(());
        }
        active[i] = true;
        let body = &bodies[i];
        let calls = body
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
            .filter_map(|inst| {
                if let Op::Call(Target::Function(call), ..) = &inst.op {
                    Some((call.function, &inst.span))
                } else {
                    None
                }
            });
        // An installed handler can call back into the installer through a helper.
        let methods = body
            .installations
            .iter()
            .flat_map(|h| h.methods.iter().map(|method| (method.function, &h.span)));
        for (callee, site) in calls.chain(methods) {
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
