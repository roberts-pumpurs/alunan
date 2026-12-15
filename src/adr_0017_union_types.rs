use crate::{
    diagnostic::{Error, Result},
    syntax::TypeName,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Errors(u8);

impl Errors {
    pub const READ: Self = Self(1);
    pub const WRITE: Self = Self(2);
    pub const MEMORY: Self = Self(4);
    pub const FULL: Self = Self(8);
    const MEMBERS: [(&'static str, Self); 4] = [
        ("ReadError", Self::READ),
        ("WriteError", Self::WRITE),
        ("OutOfMemory", Self::MEMORY),
        ("Full", Self::FULL),
    ];

    pub fn parse(t: &TypeName) -> Result<Self> {
        let parts = if t.name == "|" {
            &t.args[..]
        } else {
            std::slice::from_ref(t)
        };
        let mut errors = Self(0);
        for part in parts {
            let Some(&(_, error)) = Self::MEMBERS.iter().find(|(name, _)| {
                *name == part.name && part.args.is_empty() && part.bound.is_none()
            }) else {
                return Err(Error::new(part.span.clone(), "expected an error type"));
            };
            if errors.contains(error) {
                return Err(Error::new(part.span.clone(), "duplicate error in union"));
            }
            errors.0 |= error.0;
        }
        Ok(errors)
    }

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn name(self) -> String {
        Self::MEMBERS
            .iter()
            .filter_map(|(name, error)| self.contains(*error).then_some(*name))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}
