use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
};

pub fn success_type(result: Ty, caller: &Signature, site: Span) -> Result<Ty> {
    let Ty::Result(success, errors) = result else {
        return Err(Error::new(site, "`?` requires a Result value"));
    };
    if !matches!(caller.result, Ty::Result(_, allowed) if allowed.contains(errors)) {
        let errors = match caller.result {
            Ty::Result(_, allowed) => errors.except(allowed),
            _ => errors,
        }
        .name();
        return Err(
            Error::new(site, format!("cannot propagate {errors} here")).related(
                caller.span.clone(),
                format!("this function cannot return {errors}"),
            ),
        );
    }
    Ok(success.ty())
}

pub fn failure(
    arg: &crate::syntax::Expr,
    errors: crate::data::Errors,
) -> Result<crate::stream::Failure> {
    use crate::{data::Errors, stream::Failure, syntax::Kind};
    use std::io::ErrorKind;
    let (family, variant) = match &arg.kind {
        Kind::Member(receiver, variant) => match &receiver.kind {
            Kind::Name(name) => (name.as_str(), variant.as_str()),
            _ => ("", ""),
        },
        Kind::Name(name) => (name.as_str(), ""),
        _ => ("", ""),
    };
    match (family, variant) {
        ("WriteError", "BrokenPipe") if errors.contains(Errors::WRITE) => {
            Ok(Failure::Write(ErrorKind::BrokenPipe))
        }
        ("WriteError", "Full") if errors.contains(Errors::WRITE) => {
            Ok(Failure::Write(ErrorKind::StorageFull))
        }
        ("ReadError", "Failed") if errors.contains(Errors::READ) => {
            Ok(Failure::Read(ErrorKind::Other))
        }
        ("ReadError", "LineTooLong") if errors.contains(Errors::READ) => Ok(Failure::LineTooLong),
        ("OutOfMemory", "") if errors.contains(Errors::MEMORY) => Ok(Failure::OutOfMemory),
        ("Full", "") if errors.contains(Errors::FULL) => Ok(Failure::Full),
        ("Overflow", "") if errors.contains(Errors::OVERFLOW) => Ok(Failure::Overflow),
        ("BoundsError", "") if errors.contains(Errors::BOUNDS) => Ok(Failure::BoundsError),
        _ => Err(Error::new(
            arg.span.clone(),
            format!("invalid error for {}", errors.name()),
        )),
    }
}
