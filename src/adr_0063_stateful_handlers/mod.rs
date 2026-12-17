use crate::{
    data::{Body, LocalId, Span, Ty},
    diagnostic::{Error, Result},
    effects::{Effect, Handler},
    ownership::Access,
    syntax::StateArg,
};

// Keep the capture and its ancestors exclusive through argument
// evaluation. CheckLive at installation and later uses of sibling
// views expose their ranges to ADR 0060 in either borrow order.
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
            .any(|&other| contains(body, other, id) || contains(body, id, other))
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
    lookup: impl Fn(&str, &Span, Access) -> Result<(LocalId, bool)>,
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
    for (StateArg { name, access, span }, (required, expected)) in
        args.iter().zip(&handler.captures)
    {
        if access != required {
            return Err(Error::new(
                span.clone(),
                match required {
                    Access::Shared => "handler requires a shared borrow with &",
                    Access::Exclusive => "handler requires a mutable borrow with &mut",
                },
            ));
        }
        let (id, mutable) = lookup(name, span, *access)?;
        let actual = body.locals[id].0;
        if *access == Access::Exclusive && !mutable && !matches!(actual, Ty::SelfRef(_, Some(_))) {
            return Err(Error::new(
                span.clone(),
                format!("cannot borrow immutable `{name}` as mutable"),
            ));
        }
        let compatible = match (*expected, actual) {
            (Ty::SelfRef(want, _), Ty::Record(got)) => want == got,
            (Ty::SelfRef(want, None), Ty::SelfRef(got, _)) => want == got,
            (Ty::AppendFile(want), Ty::AppendFile(got) | Ty::OwnedFile(got)) => {
                want.accepts_policy(got)
            }
            (Ty::Buffer(_), Ty::Buffer(_)) | (Ty::Allocator(_), Ty::Allocator(_)) => true,
            _ => *expected == actual,
        };
        if !compatible {
            let borrow = if *access == Access::Shared {
                "&"
            } else {
                "&mut "
            };
            return Err(Error::new(
                span.clone(),
                format!(
                    "expected {borrow}{}, found {borrow}{}",
                    expected.name(aliases),
                    actual.name(aliases)
                ),
            ));
        }
        if let Some(first) = ids.iter().zip(args).position(|(&other, prior)| {
            (*access == Access::Exclusive || prior.access == Access::Exclusive)
                && (contains(body, id, other) || contains(body, other, id))
        }) {
            return Err(
                Error::new(span.clone(), format!("cannot borrow `{name}` twice"))
                    .related(args[first].span.clone(), "first borrow"),
            );
        }
        ids.push(id);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests;
