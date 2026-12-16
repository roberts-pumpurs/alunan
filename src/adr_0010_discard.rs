use crate::{
    data::{Span, Ty},
    diagnostic::{Error, Result},
};

pub fn check_statement(
    aliases: &crate::aliases::Aliases,
    ty: Ty,
    discarded: bool,
    span: Span,
) -> Result<()> {
    if ty.owns_file() {
        return Err(Error::new(
            span,
            "cannot discard an append owner, close or transfer the file",
        ));
    }
    if ty.holds_buffer() {
        return Err(Error::new(
            span,
            "cannot discard an owner, release or transfer the buffer",
        ));
    }
    if !discarded && ty != Ty::Unit {
        return Err(Error::new(
            span,
            format!(
                "unused {} value, use it or explicitly discard it",
                ty.name(aliases)
            ),
        ));
    }
    Ok(())
}
