use crate::{
    data::{ResultShape, Scalar, Ty},
    diagnostic::{Error, Result},
    syntax::TypeName,
};

// The set is a compile-time fact. Each runtime value carries just its
// member tag, independent of the order and nesting of the source aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Scalars(u16);

impl Scalars {
    const MEMBERS: [Scalar; 9] = [
        Scalar::Int,
        Scalar::Unit,
        Scalar::Bool,
        Scalar::U8,
        Scalar::U32,
        Scalar::U64,
        Scalar::Usize,
        Scalar::Float,
        Scalar::I64,
    ];

    pub fn parse(parts: &[TypeName], aliases: &crate::aliases::Aliases) -> Result<Ty> {
        let mut set = Self(0);
        for part in parts {
            let ty = aliases.ty(part)?;
            if let Ty::Union(other) = ty {
                set.0 |= other.0;
            } else if let Some(ResultShape::Scalar(s)) = ResultShape::from_value(ty) {
                set.0 |= 1 << s as u8;
            } else {
                return Err(Error::new(
                    part.span.clone(),
                    "expected a scalar union member",
                ));
            }
        }
        Ok(set.shape().ty())
    }

    pub fn one(member: Scalar) -> Self {
        Self(1 << member as u8)
    }

    pub fn from_shape(shape: ResultShape) -> Option<Self> {
        match shape {
            ResultShape::Scalar(s) => Some(Self::one(s)),
            ResultShape::Union(set) => Some(set),
            _ => None,
        }
    }

    pub fn shape(self) -> ResultShape {
        if self.0.is_power_of_two() {
            ResultShape::Scalar(self.members().next().unwrap())
        } else {
            ResultShape::Union(self)
        }
    }

    pub fn contains(self, scalar: Scalar) -> bool {
        self.0 & (1 << scalar as u8) != 0
    }

    pub fn includes(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn members(self) -> impl Iterator<Item = Scalar> {
        Self::MEMBERS.into_iter().filter(move |s| self.contains(*s))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
// First mask: members without owners. Second mask: members needing two words,
// including single-field wrappers of two-word errors.
// A plain pair appears in both. Only an owned pair needs space for
// a full buffer and a separate word for the second field.
pub struct Errors(u64, u64);

impl Errors {
    pub const CAPACITY: usize = u64::BITS as usize - Self::MEMBERS.len();
    pub const READ: Self = Self(1, 0);
    pub const WRITE: Self = Self(2, 0);
    pub const MEMORY: Self = Self(4, 0);
    pub const FULL: Self = Self(8, 0);
    pub const OVERFLOW: Self = Self(16, 0);
    pub const BOUNDS: Self = Self(32, 0);
    pub const PANIC: Self = Self(64, 0);
    pub const UTF8: Self = Self(128, 0);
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

    pub fn declared(index: usize, paired: bool) -> Option<Self> {
        1u64.checked_shl((Self::MEMBERS.len() + index) as u32)
            .map(|bit| Self(bit, if paired { bit } else { 0 }))
    }

    pub fn owned_pair(index: usize) -> Option<Self> {
        Self::declared(index, true).map(|pair| Self(0, pair.1))
    }

    fn members(self) -> u64 {
        self.0 | self.1
    }

    pub fn iter(self) -> impl Iterator<Item = Self> {
        let mut bits = self.members();
        std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let bit = 1u64 << bits.trailing_zeros();
            bits &= !bit;
            Some(Self(self.0 & bit, self.1 & bit))
        })
    }

    pub fn owns(self) -> bool {
        self.1 & !self.0 != 0
    }

    pub fn tag(self) -> u32 {
        debug_assert!(self.single());
        self.members().trailing_zeros() + 1
    }

    pub fn member(name: &str) -> Option<Self> {
        Self::MEMBERS.iter().find(|(n, _)| *n == name).map(|p| p.1)
    }

    pub fn parse(t: &TypeName, aliases: &crate::aliases::Aliases) -> Result<Self> {
        Self::parse_in(t, aliases, None)
    }

    pub fn parse_in(
        t: &TypeName,
        aliases: &crate::aliases::Aliases,
        owner: Option<&crate::adr_0018_finish::Owner<'_>>,
    ) -> Result<Self> {
        let parts = if t.name == "|" {
            &t.args[..]
        } else {
            std::slice::from_ref(t)
        };
        let mut errors = Self(0, 0);
        for part in parts {
            if part.name == "FinishError" && part.bound.is_none() {
                let args = crate::adr_0018_finish::Arguments::from_types(part, aliases, owner)?;
                errors = errors.union(aliases.finish.intern(args, aliases, &part.span)?);
                continue;
            }
            let Some(error) = aliases
                .errors(&part.name)
                .filter(|_| part.args.is_empty() && part.bound.is_none())
            else {
                return Err(Error::new(part.span.clone(), "expected an error type"));
            };
            aliases.check_error_type(error, &part.span)?;
            errors = errors.union(error);
        }
        Ok(errors)
    }

    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0, self.1 | other.1)
    }

    pub fn paired(self) -> bool {
        self.1 != 0
    }

    pub fn single(self) -> bool {
        self.members().is_power_of_two()
    }

    pub fn except(self, allowed: Self) -> Self {
        Self(self.0 & !allowed.0, self.1 & !allowed.1)
    }

    pub fn contains(self, other: Self) -> bool {
        self.members() & other.members() == other.members()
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
    #[test]
    fn float_union_does_not_prove_bounds_from_unequal_bits() {
        let bad = "fn read(data: Bytes) -> u8 {
            if -0.0 == 0.0 { return data[0]; }
            b'x'
        }";
        let e = compile(bad).err().unwrap();
        assert!(e.message.contains("cannot prove the byte index"), "{e:?}");
    }

    #[test]
    fn scalar_union_inclusion_agrees_with_all_member_patterns() {
        let sets = (1..1 << super::Scalars::MEMBERS.len()).map(super::Scalars);
        for src in sets.clone() {
            for dst in sets.clone() {
                let covered = src
                    .members()
                    .all(|member| dst.members().any(|m| m == member));
                assert_eq!(dst.includes(src), covered, "{src:?} into {dst:?}");
            }
        }
    }

    #[test]
    fn scalar_union_widening_accepts_exactly_the_subsets() {
        let names = ["Int", "usize", "Unit", "u8", "Bool"];
        let union = |mask: u8| {
            names
                .iter()
                .enumerate()
                .filter_map(|(i, name)| (mask & (1 << i) != 0).then_some(*name))
                .collect::<Vec<_>>()
                .join(" | ")
        };
        for src in 1u8..32 {
            let from = union(src);
            let value = if src.is_power_of_two() { "x" } else { "move x" };
            for dst in 1u8..32 {
                let to = union(dst);
                let source = format!("fn widen(x: {from}) -> {to} {{ {value} }}");
                let checked = compile(&source);
                if src & dst == src {
                    checked.unwrap_or_else(|e| panic!("{source}: {e:?}"));
                } else {
                    let err = checked.err().unwrap_or_else(|| panic!("accepted {source}"));
                    assert!(err.message.contains("expected"), "{source}: {err:?}");
                }
            }
        }
    }

    #[test]
    fn scalar_union_checks_alias_coverage_moves_and_arithmetic_after_projection() {
        let src = include_str!("../tests/programs/scalar-union.alu");
        let err = compile(include_str!("../tests/programs/scalar-union-missing.alu"))
            .err()
            .unwrap();
        assert_eq!(err.message, "missing match arm for union member u8");
        compile(&src.replace("let signed: Int", "let signed: Int | Int")).unwrap();
        for (old, new, reason) in [
            (
                "n: Count =>",
                "_: usize => 0, n: Count =>",
                "invalid union member Count",
            ),
            ("copy token", "token", "use move to transfer a union"),
            ("copy token", "move token", "use of a moved union"),
            (
                "let valid =",
                "let early = move choice; let valid =",
                "use of a moved union",
            ),
            (
                "let { token } = move saved;",
                "let token = saved.token;",
                "split the struct",
            ),
            (
                "fn main",
                "fn pick(b: Bool) -> Unit { let choice = if b { 1 } else { false }; } fn main",
                "if branches must produce the same type",
            ),
            (
                "fn main",
                "fn tooBig() -> Int | Bool { 9223372036854775808 } fn main",
                "literal does not fit Int",
            ),
        ] {
            let err = compile(&src.replace(old, new))
                .err()
                .unwrap_or_else(|| panic!("accepted {new}"));
            assert!(err.message.contains(reason), "{err:?}");
        }
        let read = "fn read(index: usize | Bool, data: Bytes) -> u8 {
            match move index { i: usize => data[i], _: Bool => 0u8 }
        }";
        assert!(
            compile(read)
                .err()
                .unwrap()
                .message
                .contains("cannot prove the byte index")
        );
        compile(&read.replace(
            "data[i]",
            "match i < data.len() { true => data[i], false => 0u8 }",
        ))
        .unwrap();
    }
}
