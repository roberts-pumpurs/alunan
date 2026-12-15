use crate::{
    compiler::parse::{Kind, Statement, Stmt},
    data::{Body, LocalId, Op, Span, Ty},
    diagnostic::{Error, Result},
};
use std::collections::HashMap;

// Only += can change an existing local. A positive unconditional step on a
// bounded outer local guarantees progress once arithmetic has been checked.
pub fn progress(body: &[Stmt], outer: &HashMap<String, (LocalId, bool)>, span: Span) -> Result<()> {
    for s in body {
        if let Statement::Increment(name, value) = &s.kind
            && outer.contains_key(name)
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

pub fn check_calls(bodies: &[Body]) -> Result<()> {
    fn visit(i: usize, bodies: &[Body], active: &mut [bool], done: &mut [bool]) -> Result<()> {
        if done[i] {
            return Ok(());
        }
        active[i] = true;
        for (_, block) in bodies[i].blocks.iter() {
            for instruction in &block.instructions {
                if let Op::Call(callee, _) = instruction.op {
                    if active[callee] {
                        return Err(Error::new(
                            instruction.span.clone(),
                            "recursive calls are unsupported",
                        ));
                    }
                    visit(callee, bodies, active, done)?;
                }
            }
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
