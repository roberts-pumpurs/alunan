use crate::{
    data::{BlockId, Body, Exit, LocalId, Op, Signature, Span, Target, Ty},
    diagnostic::{Error, Result},
    syntax::{Kind, Statement, Stmt},
};
use std::collections::HashMap;

// Handlers can only increment a captured counter. Ordinary assignments
// inside the loop can undo progress, even in a nested branch.
fn resets(body: &[Stmt], name: &str) -> bool {
    body.iter().any(|stmt| match &stmt.kind {
        Statement::Store(place, _) => matches!(&place.kind, Kind::Name(n) if n == name),
        Statement::If(_, yes, no) => resets(yes, name) || resets(no, name),
        Statement::While(_, inner) | Statement::Loop(inner) => resets(inner, name),
        _ => false,
    })
}

pub fn progress(body: &[Stmt], outer: &HashMap<String, (LocalId, bool)>, span: Span) -> Result<()> {
    for s in body {
        if let Statement::Increment(name, value) = &s.kind
            && outer.contains_key(name)
            && !resets(body, name)
            && matches!(value.kind, Kind::Constant(1.., Ty::Usize))
        {
            return Ok(());
        }
    }
    Err(Error::new(
        span,
        "cannot prove loop progress on every back edge",
    ))
}

// The first supported unbounded loop starts with a fallible input
// request. Reject a spin or discarded result even in a Stall function.
pub fn stream_loop(
    body: &Body,
    head: BlockId,
    signatures: &[Signature],
    span: &Span,
) -> Result<()> {
    let block = &body.blocks[head];
    if let Exit::Propagate { result, .. } = block.exit
        && body.locals[result].0 == Ty::ReadResult
        && block.instructions.iter().any(|inst| {
            inst.dest == result
                && match &inst.op {
                    Op::Read(_) | Op::Call(Target::Operation { .. }, ..) => true,
                    Op::Call(Target::Function(call), ..) => {
                        !signatures[call.function].needs.is_empty()
                    }
                    _ => false,
                }
        })
    {
        return Ok(());
    }
    Err(Error::new(
        span.clone(),
        "expected an unconditional read with `?` in the stream loop",
    ))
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
