use crate::{
    data::{Span, Ty},
    diagnostic::{Error, Result},
};

pub fn check_statement(ty: Ty, discarded: bool, span: Span) -> Result<()> {
    if !discarded && ty != Ty::Unit {
        return Err(Error::new(
            span,
            format!(
                "unused {} value, use it or explicitly discard it",
                ty.name()
            ),
        ));
    }
    Ok(())
}
