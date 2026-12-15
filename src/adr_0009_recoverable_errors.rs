use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
};

pub fn success_type(result: Ty, caller: &Signature, site: Span) -> Result<Ty> {
    let (success, errors) = match result {
        Ty::WriteResult => (Ty::Unit, "WriteError"),
        Ty::ReportResult => (Ty::Bool, "WriteError"),
        Ty::ReadResult => (Ty::Usize, "ReadError"),
        Ty::SearchResult => (Ty::Bool, "ReadError | WriteError"),
        _ => return Err(Error::new(site, "`?` requires a Result value")),
    };
    let allowed = match caller.result {
        Ty::SearchResult => true,
        Ty::WriteResult | Ty::ReportResult => matches!(result, Ty::ReportResult | Ty::WriteResult),
        Ty::ReadResult => result == Ty::ReadResult,
        _ => false,
    };
    if !allowed {
        return Err(
            Error::new(site, format!("cannot propagate {errors} here")).related(
                caller.span.clone(),
                format!("this function cannot return {errors}"),
            ),
        );
    }
    Ok(success)
}
