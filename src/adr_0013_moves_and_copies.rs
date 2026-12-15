use crate::{
    data::{Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Expr, Kind},
};

pub fn check_copy(ty: Ty, span: &Span) -> Result<()> {
    let message = match ty {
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
