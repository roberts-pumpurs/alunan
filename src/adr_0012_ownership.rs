use crate::{
    data::{Place, Span},
    diagnostic::{Error, Result},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Access {
    Shared,
    Exclusive,
}

// Direct call arguments cannot escape. A later argument can borrow the
// same field only if both accesses are shared, even across nested calls.
pub struct Loan {
    pub place: Place,
    pub access: Access,
    pub span: Span,
}

impl Loan {
    pub fn conflicts(&self, place: Place, access: Access) -> bool {
        self.place.local == place.local
            && (self.place.field.is_none()
                || place.field.is_none()
                || self.place.field == place.field)
            && (self.access == Access::Exclusive || access == Access::Exclusive)
    }
}

pub fn check(loans: &[Loan], place: Place, access: Access, name: &str, span: &Span) -> Result<()> {
    if let Some(first) = loans.iter().find(|loan| loan.conflicts(place, access)) {
        return Err(
            Error::new(span.clone(), format!("`{name}` is already borrowed"))
                .related(first.span.clone(), "borrowed here"),
        );
    }
    Ok(())
}
