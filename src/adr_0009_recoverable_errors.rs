use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
};

pub fn success_type(result: Ty, caller: &Signature, site: Span) -> Result<Ty> {
    let success = match result {
        Ty::WriteResult => Ty::Unit,
        Ty::ReportResult => Ty::Bool,
        _ => return Err(Error::new(site, "`?` requires a Result value")),
    };
    if !matches!(caller.result, Ty::ReportResult | Ty::WriteResult) {
        return Err(
            Error::new(site, "cannot propagate WriteError here").related(
                caller.span.clone(),
                "this function cannot return WriteError",
            ),
        );
    }
    Ok(success)
}
