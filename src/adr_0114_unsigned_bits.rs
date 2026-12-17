//! Width follows the Alunan operand type, even when building a 32-bit target
//! with a 64-bit compiler. A shift count is a usize, never a second operand
//! whose type silently changes the width of the result.
use crate::data::Ty;

impl Ty {
    pub fn unsigned_bits(self) -> Option<u32> {
        match self {
            Self::U8 => Some(8),
            Self::U32 => Some(32),
            Self::U64 => Some(64),
            Self::Usize => Some(crate::adr_0069_compilation_targets::current().bits),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Conversion {
    WidenUsize,
    WidenU32,
    WidenU64,
    LowByte,
    ToInt,
}
impl Conversion {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "widenUsize" => Self::WidenUsize,
            "widenU32" => Self::WidenU32,
            "widenU64" => Self::WidenU64,
            "lowByte" => Self::LowByte,
            "toInt" => Self::ToInt,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::WidenUsize => "widenUsize",
            Self::WidenU32 => "widenU32",
            Self::WidenU64 => "widenU64",
            Self::LowByte => "lowByte",
            Self::ToInt => "toInt",
        }
    }

    pub fn result(self, input: Ty) -> Option<Ty> {
        Some(match (self, input) {
            (Self::WidenUsize, Ty::U8 | Ty::U32) => Ty::Usize,
            (Self::WidenU32, Ty::U8) => Ty::U32,
            (Self::WidenU64, Ty::U8 | Ty::U32 | Ty::Usize) => Ty::U64,
            (Self::LowByte, Ty::U32 | Ty::U64 | Ty::Usize) => Ty::U8,
            (Self::ToInt, Ty::Usize) => Ty::Int,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bits {
    And,
    Or,
    Xor,
    Left,
    Right,
    RotateLeft,
}
impl Bits {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "bitAnd" => Self::And,
            "bitOr" => Self::Or,
            "bitXor" => Self::Xor,
            "shiftLeft" => Self::Left,
            "shiftRight" => Self::Right,
            "rotateLeft" => Self::RotateLeft,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::And => "bitAnd",
            Self::Or => "bitOr",
            Self::Xor => "bitXor",
            Self::Left => "shiftLeft",
            Self::Right => "shiftRight",
            Self::RotateLeft => "rotateLeft",
        }
    }

    pub fn uses_count(self) -> bool {
        matches!(self, Self::Left | Self::Right | Self::RotateLeft)
    }

    pub fn eval(self, ty: Ty, x: usize, y: usize) -> Option<usize> {
        let width = ty.unsigned_bits()?;
        let mask = usize::MAX >> (usize::BITS - width);
        Some(match self {
            Self::And => x & y,
            Self::Or => x | y,
            Self::Xor => x ^ y,
            Self::Left | Self::Right if y >= width as usize => return None,
            Self::Left => (x << y) & mask,
            Self::Right => x >> y,
            Self::RotateLeft => {
                let count = y % width as usize;
                if count == 0 {
                    x
                } else {
                    ((x << count) | (x >> (width as usize - count))) & mask
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn to_int_preserves_the_guarded_value_until_reassignment() {
        compile(
            "fn shift(n: usize) -> u8 {
                if n <= 255 && toInt(n) < 8 { return shiftLeft(1u8, n); }
                0u8
            }",
        )
        .unwrap();
        let source = "fn code(status: usize, next: usize) -> Int {
            let mut n = status;
            if n <= 255 { n = next; return toInt(n); }
            2
        }";
        let error = compile(source).err().unwrap();
        assert!(error.message.contains("fits Int"), "{error:?}");
        assert_eq!(&source[error.span], "toInt(n)");
    }

    #[test]
    fn to_int_requires_an_explicit_conversion_from_usize() {
        for ty in ["u8", "u32", "u64", "Int", "i64", "Bool"] {
            let source = format!("fn code(n: {ty}) -> Int {{ toInt(n) }}");
            let error = compile(&source).err().unwrap();
            assert!(error.message.contains("toInt cannot convert"), "{error:?}");
        }
        assert!(compile("fn code(n: usize) -> Int { if n <= 255 { n } else { 2 } }").is_err());
    }

    #[test]
    fn shift_count_must_fit_the_operand_on_every_path() {
        compile("fn shift(x: u8, n: usize) -> u8 { if n < 8 { return shiftLeft(x, n); } 0u8 }")
            .unwrap();
        compile("fn digit(i: usize) -> u8 { let a = b\"0123456789abcdef\"; a[bitAnd(i, 0xF)] }")
            .unwrap();
        for src in [
            "fn shift(x: u8, n: usize) -> u8 { if n <= 8 { return shiftLeft(x, n); } 0u8 }",
            "fn shift(x: u32) -> u32 { shiftRight(x, 32) }",
            "fn shift(x: u64) -> u64 { shiftLeft(x, 64) }",
        ] {
            let error = compile(src).err().unwrap();
            assert!(error.message.contains("shift count"), "{error:?}");
        }
    }

    #[test]
    fn no_implicit_narrowing_or_mixed_bit_widths() {
        for expr in [
            "0x100u8",
            "0x100000000u32",
            "0xg",
            "0x",
            "bitOr(1u8, 2u32)",
            "widenUsize(1u64)",
            "widenU32(1)",
            "lowByte(true)",
            "shiftLeft(1u64, 1u32)",
        ] {
            assert!(
                compile(&format!("fn bad() -> Unit {{ discard {expr}; }}")).is_err(),
                "{expr}"
            );
        }
    }
}
