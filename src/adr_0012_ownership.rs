use crate::{
    data::{LocalId, Span},
    diagnostic::{Error, Result},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Shared,
    Exclusive,
}

// Direct call arguments cannot escape. A later argument can borrow the
// same local only if both accesses are shared, even across nested calls.
pub struct Loan {
    pub local: LocalId,
    pub access: Access,
    pub span: Span,
}

pub fn check(
    loans: &[Loan],
    local: LocalId,
    access: Access,
    name: &str,
    span: &Span,
) -> Result<()> {
    if let Some(first) = loans.iter().find(|loan| {
        loan.local == local && (loan.access == Access::Exclusive || access == Access::Exclusive)
    }) {
        return Err(Error::new(
            span.clone(),
            format!("`{name}` is already borrowed for this call"),
        )
        .related(first.span.clone(), "borrowed here"));
    }
    Ok(())
}
