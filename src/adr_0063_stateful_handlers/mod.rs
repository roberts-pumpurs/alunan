use crate::{
    data::{Body, LocalId, Span, Ty},
    diagnostic::{Error, Result},
    effects::{Effect, Handler},
    syntax::StateArg,
};

// Reserve the backing array for the whole handled expression, including
// while evaluating arguments. A handler can use its capture at any call.
pub fn check_access(
    body: &Body,
    active: &[(Effect, usize)],
    id: LocalId,
    name: &str,
    span: &Span,
) -> Result<()> {
    for &(_, slot) in active {
        let installation = &body.installations[slot];
        if installation
            .captures
            .iter()
            .any(|&other| body.array_owner(other) == body.array_owner(id))
        {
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

// Never lend a view together with its parent, in either argument order.
// For separate views, CheckLive at installation keeps both loans live
// through the second borrow. ADR 0060 checks their actual byte ranges.
fn contains(body: &Body, parent: LocalId, child: LocalId) -> bool {
    std::iter::successors(Some(child), |&id| body.slice_parents.get(id).copied())
        .any(|id| id == parent)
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
        let file = matches!((*expected,actual), (Ty::AppendFile(want),Ty::AppendFile(got) | Ty::OwnedFile(got)) if want.accepts_policy(got));
        if !file
            && !matches!(
                (actual, *expected),
                (Ty::Buffer(_), Ty::Buffer(_)) | (Ty::Allocator(_), Ty::Allocator(_))
            )
            && actual != *expected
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
        if let Some(first) = ids
            .iter()
            .position(|&other| contains(body, id, other) || contains(body, other, id))
        {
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
