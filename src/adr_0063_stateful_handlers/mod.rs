use crate::{
    data::{Body, LocalId, Span, Ty},
    diagnostic::{Error, Result},
    effects::{Effect, Handler},
    syntax::StateArg,
};

// Only whole locals can be borrowed. Every loan ends with its handle expression.
pub fn check_access(
    body: &Body,
    active: &[(Effect, usize)],
    id: LocalId,
    name: &str,
    span: &Span,
) -> Result<()> {
    for &(_, slot) in active {
        let installation = &body.installations[slot];
        if installation.captures.contains(&id) {
            return Err(Error::new(
                span.clone(),
                format!("`{name}` is already mutably borrowed"),
            )
            .related(
                installation.span.clone(),
                "handler holds the borrow until this expression ends",
            ));
        }
    }
    Ok(())
}

pub fn bind(
    aliases: &crate::aliases::Aliases,
    handler: &Handler,
    args: &[StateArg],
    site: &Span,
    body: &Body,
    lookup: impl Fn(&str, &Span) -> Result<(LocalId, bool)>,
) -> Result<Vec<LocalId>> {
    if handler.captures.len() != args.len() {
        return Err(Error::new(
            site.clone(),
            format!(
                "{} expects {} state arguments, got {}",
                handler.name,
                handler.captures.len(),
                args.len()
            ),
        ));
    }
    let mut ids = Vec::new();
    for (StateArg { name, span }, (_, expected)) in args.iter().zip(&handler.captures) {
        let (id, mutable) = lookup(name, span)?;
        if !mutable {
            return Err(Error::new(
                span.clone(),
                format!("cannot borrow immutable `{name}` as mutable"),
            ));
        }
        let actual = body.locals[id].0;
        if !matches!(
            (actual, *expected),
            (Ty::Buffer(_), Ty::Buffer(_)) | (Ty::Allocator(_), Ty::Allocator(_))
        ) && actual != *expected
        {
            return Err(Error::new(
                span.clone(),
                format!(
                    "expected &mut {}, found &mut {}",
                    expected.name(aliases),
                    actual.name(aliases)
                ),
            ));
        }
        if let Some(first) = ids.iter().position(|&other| other == id) {
            return Err(
                Error::new(span.clone(), format!("cannot borrow `{name}` twice"))
                    .related(args[first].span.clone(), "first mutable borrow"),
            );
        }
        ids.push(id);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests;
