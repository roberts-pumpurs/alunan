use crate::{
    diagnostic::{Error, Result},
    syntax::TypeName,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Errors(u64);

impl Errors {
    pub const READ: Self = Self(1);
    pub const WRITE: Self = Self(2);
    pub const MEMORY: Self = Self(4);
    pub const FULL: Self = Self(8);
    pub const OVERFLOW: Self = Self(16);
    pub const BOUNDS: Self = Self(32);
    pub const PANIC: Self = Self(64);
    pub const UTF8: Self = Self(128);
    pub const MEMBERS: [(&'static str, Self); 8] = [
        ("Utf8Error", Self::UTF8),
        ("PanicInfo", Self::PANIC),
        ("ReadError", Self::READ),
        ("WriteError", Self::WRITE),
        ("OutOfMemory", Self::MEMORY),
        ("Full", Self::FULL),
        ("Overflow", Self::OVERFLOW),
        ("BoundsError", Self::BOUNDS),
    ];

    pub fn declared(index: usize) -> Option<Self> {
        1u64.checked_shl((Self::MEMBERS.len() + index) as u32)
            .map(Self)
    }

    pub fn tag(self) -> u32 {
        debug_assert!(self.0.is_power_of_two());
        self.0.trailing_zeros() + 1
    }

    pub fn member(name: &str) -> Option<Self> {
        Self::MEMBERS.iter().find(|(n, _)| *n == name).map(|p| p.1)
    }

    pub fn parse(t: &TypeName, aliases: &crate::aliases::Aliases) -> Result<Self> {
        let parts = if t.name == "|" {
            &t.args[..]
        } else {
            std::slice::from_ref(t)
        };
        let mut errors = Self(0);
        for part in parts {
            let Some(error) = aliases
                .errors(&part.name)
                .filter(|_| part.args.is_empty() && part.bound.is_none())
            else {
                return Err(Error::new(part.span.clone(), "expected an error type"));
            };
            errors.0 |= error.0;
        }
        Ok(errors)
    }

    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn single(self) -> bool {
        self.0.is_power_of_two()
    }

    pub fn except(self, allowed: Self) -> Self {
        Self(self.0 & !allowed.0)
    }

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn name(self, aliases: &crate::aliases::Aliases) -> String {
        Self::MEMBERS
            .iter()
            .filter_map(|(name, error)| self.contains(*error).then_some(*name))
            .chain(
                aliases
                    .enums()
                    .filter_map(|(member, name, _)| self.contains(member).then_some(name)),
            )
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

#[cfg(test)]
mod tests {
    use crate::{compiler::compile, stream::Failure};
    use std::io;

    #[test]
    fn union_members_flatten_across_forward_aliases() {
        let source = include_str!("../tests/programs/unions.alu");
        let p = compile(source).unwrap();
        assert_eq!(
            p.stream(b"x", &mut io::empty(), &mut Vec::new()),
            Some(Err(Failure::Read(io::ErrorKind::Other)))
        );
        let narrower = source.replace("Io | OutOfMemory", "OutOfMemory");
        assert!(
            compile(&narrower)
                .err()
                .unwrap()
                .message
                .contains("cannot propagate")
        );
        let cyclic = include_str!("../tests/programs/cyclic.alu");
        assert!(
            compile(cyclic)
                .err()
                .unwrap()
                .message
                .contains("cyclic type alias")
        );
    }
}
