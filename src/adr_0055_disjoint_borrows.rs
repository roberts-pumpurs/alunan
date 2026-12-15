use crate::data::LocalId;
use z3::ast::{Bool, Int};

// Offsets are relative to the original array. Keep the individual
// terms so nested views never require a runtime address comparison.
#[derive(Clone, PartialEq, Eq)]
pub struct Region {
    offsets: Vec<LocalId>,
    start: LocalId,
    end: LocalId,
}

impl Region {
    pub fn new(start: LocalId, end: LocalId) -> Self {
        Self {
            offsets: Vec::new(),
            start,
            end,
        }
    }

    pub fn slice(&self, start: LocalId, end: LocalId) -> Self {
        let mut offsets = self.offsets.clone();
        offsets.push(self.start);
        Self {
            offsets,
            start,
            end,
        }
    }

    fn bounds(&self, term: &mut impl FnMut(LocalId) -> Int) -> (Int, Int) {
        let offset = self
            .offsets
            .iter()
            .fold(Int::from_i64(0), |sum, &id| sum + term(id));
        (&offset + term(self.start), offset + term(self.end))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Write {
    Byte(LocalId),
    Whole,
}

impl Write {
    pub fn overlaps(&self, region: &Region, mut term: impl FnMut(LocalId) -> Int) -> Bool {
        let (a, b) = region.bounds(&mut term);
        match self {
            Self::Byte(id) => {
                let i = term(*id);
                Bool::and(&[a.le(&i), i.lt(&b)])
            }
            Self::Whole => a.lt(&b),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn disjoint_writes_agree_with_every_subrange_of_four_bytes() {
        for start in 0..=4 {
            for end in start..=4 {
                for i in 0..4 {
                    let source = format!(
                        "fn test() -> usize {{
                        let mut data = [0u8; 4];
                        let view = &data[{start}..{end}];
                        data[{i}] = b'x';
                        view.len()
                    }}"
                    );
                    let error = compile(&source).err();
                    assert_eq!(
                        error.is_some(),
                        (start..end).contains(&i),
                        "{source} {error:?}"
                    );
                    if let Some(error) = error {
                        assert!(error.message.contains("disjoint"));
                    }
                }
            }
        }
    }

    #[test]
    fn disjoint_writes_use_the_original_offset_and_snapshot() {
        let source = include_str!("../tests/programs/adjacent-write.alu");
        compile(source).unwrap();
        for bad in [
            source.replace("used <= index", "used <= data.len()"),
            source.replace("data[index] =", "let mut i = index; i = 0; data[i] ="),
            source.replace("data[2] =", "data[3] ="),
            source.replace(
                "let last = &middle[2..3];",
                "let last = if used == 2 { &middle[2..3] } else { &middle[1..2] };",
            ),
            source.replace("data[2] =", "if used == 2 { data[3] = b'X'; } data[2] ="),
        ] {
            let error = compile(&bad).err().unwrap();
            assert!(
                error.message.contains("invalidate borrowed bytes"),
                "{error:?}"
            );
        }
        let bounds = source.replace("middle[1..1]", "middle[4..4]");
        assert!(
            compile(&bounds)
                .err()
                .unwrap()
                .message
                .contains("slice range")
        );
        let release = "fn bad<A>(alloc: &mut Allocator<A>) -> usize needs Free<A> {
            let mut b: Buffer<A> = Buffer.empty();
            let bytes = b.bytes();
            let empty = &bytes[0..0];
            Buffer.free(move b, alloc);
            empty.len()
        }";
        assert!(
            compile(release)
                .err()
                .unwrap()
                .message
                .contains("invalidate borrowed bytes")
        );
    }
}
