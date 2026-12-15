use crate::{
    data::{Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Expr, Kind},
};

pub fn check_copy(ty: Ty, span: &Span) -> Result<()> {
    let message = match ty {
        Ty::Result(..) => "use move to transfer a Result",
        Ty::ByteArray => "cannot copy a byte array, index it or borrow it as handler state",
        Ty::Buffer(_) | Ty::Allocator(_) => "cannot copy a buffer or allocator",
        _ => return Ok(()),
    };
    Err(Error::new(span.clone(), message))
}

pub fn moved_owner(expr: &Expr) -> Result<&str> {
    match &expr.kind {
        Kind::Move(name) => Ok(name),
        _ => Err(Error::new(
            expr.span.clone(),
            "Buffer.free requires an explicit move",
        )),
    }
}

// A binding is unavailable if any incoming path moved it. Executing a
// fresh definition in a loop makes that slot available again.
pub fn check(body: &crate::data::Body) -> Result<()> {
    use crate::data::Op;
    use std::collections::BTreeMap;
    let mut incoming = BTreeMap::from([(body.entry, BTreeMap::new())]);
    let mut work = vec![body.entry];
    while let Some(id) = work.pop() {
        let block = &body.blocks[id];
        let mut moved = incoming[&id].clone();
        for inst in &block.instructions {
            moved.remove(&inst.dest);
            if let Op::Take(src) = inst.op
                && let Some(first) = moved.insert(src, inst.span.clone())
            {
                return Err(Error::new(inst.span.clone(), "use of a moved result")
                    .related(first, "first moved here"));
            }
        }
        for next in block.exit.successors() {
            if let Some(old) = incoming.get_mut(&next) {
                let before = old.len();
                old.extend(moved.clone());
                if before == old.len() {
                    continue;
                }
            } else {
                incoming.insert(next, moved.clone());
            }
            work.push(next);
        }
    }
    Ok(())
}
