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
    if let Some(record) = ty.owned_record() {
        let name = aliases.records.name(record.id);
        let message = if let Some(storage) = ty.storage() {
            let owners = if ty.finish_recovery() {
                format!("both {} and {name}", storage.name())
            } else {
                format!("{} or {name}", storage.name())
            };
            format!(
                "cannot discard a result that can own {owners}, match it and release or transfer each owner"
            )
        } else if ty.recovery().is_some() {
            format!("cannot discard an owner in the error, bind and release or transfer {name}")
        } else {
            format!("cannot discard an owner in {name}, release or transfer each owner")
        };
        return Err(Error::new(span, message));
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
