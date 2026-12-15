use crate::{
    data::{Body, LocalId, Op, Span, Target, Ty},
    diagnostic::{Error, Result},
    syntax::{Kind, Statement, Stmt},
};
use std::collections::HashMap;

// Only += can change an existing counter, including through a handler.
// A positive unconditional step on a bounded outer local guarantees
// progress once arithmetic has been checked.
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
        let body = &bodies[i];
        let calls = body
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
            .filter_map(|inst| {
                if let Op::Call(Target::Function(call), _) = &inst.op {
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
