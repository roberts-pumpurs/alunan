use crate::data::LocalId;
use z3::ast::{Bool, Int};

// Offsets are relative to the original array. Keep the individual
// terms so nested views never require a runtime address comparison.
#[derive(Clone, PartialEq, Eq)]
pub struct Region {
    exact: bool,
    offsets: Vec<LocalId>,
    start: LocalId,
    end: LocalId,
}

impl Region {
    pub fn new(start: LocalId, end: LocalId) -> Self {
        Self {
            exact: true,
            offsets: Vec::new(),
            start,
            end,
        }
    }

    // A return contract gives the enclosing argument but no particular
    // offset inside it. Subslice indices cannot narrow this reservation.
    pub fn returned(mut self) -> Self {
        self.exact = false;
        self
    }

    pub fn slice(&self, start: LocalId, end: LocalId) -> Self {
        if !self.exact {
            return self.clone();
        }
        let mut offsets = self.offsets.clone();
        offsets.push(self.start);
        Self {
            exact: true,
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
    Slice(Region),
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
            Self::Slice(other) => {
                let (c, d) = other.bounds(&mut term);
                Bool::and(&[a.lt(&b), c.lt(&d), a.lt(&d), c.lt(&b)])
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

#[cfg(test)]
mod mutable {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    fn reject(source: &str, reason: &str) {
        let error = compile(source)
            .err()
            .unwrap_or_else(|| panic!("accepted {source}"));
        assert!(error.message.contains(reason), "{source}: {error:?}");
    }

    #[test]
    fn mutable_slices_match_explicit_byte_sets_for_every_pair() {
        let ranges = (0..=3)
            .flat_map(|start| (start..=3).map(move |end| start..end))
            .collect::<Vec<_>>();
        let source = include_str!("../tests/programs/split-overlap.alu");
        for a in &ranges {
            for b in &ranges {
                let src = source
                    .replace("0..3", &format!("{a:?}"))
                    .replace("2..5", &format!("{b:?}"));
                let conflict = a.clone().any(|i| b.contains(&i));
                if conflict {
                    reject(&src, "ranges are disjoint");
                } else {
                    compile(&src).unwrap();
                }
            }
        }
    }

    #[test]
    fn mutable_slices_require_current_indices_and_valid_endpoints() {
        let swap = include_str!("../tests/programs/split-indices.alu");
        compile(swap).unwrap();
        compile(&swap.replace("i != j", "i < j")).unwrap();
        reject(&swap.replace(" && i != j", ""), "ranges are disjoint");
        let reassigned = swap
            .replace("swap(&mut data", "let mut k = j; k = i; swap(&mut data")
            .replace("[j..j+1]", "[k..k+1]");
        reject(&reassigned, "ranges are disjoint");
        let source = include_str!("../tests/programs/split-input.alu");
        reject(&source.replace("2..2", "9..9"), "slice range");
        reject(
            &source.replace("&mut chunk[used..n]", "&mut chunk[0..n]"),
            "ranges are disjoint",
        );
        reject(
            &source.replace("let mut data", "let data"),
            "expected a mutable byte array",
        );
        reject(
            &source.replace("&mut data[1..3]", "data[1..3]"),
            "expected `&mut`",
        );
        // An untaken subtraction imposes no constraint on the parameter.
        reject(
            "fn test(i: usize) -> usize {
            if i > 0 { discard i - 1; }
            let mut a = [0u8; 1];
            let line = &a[0..1];
            if i == 0 { a[0] = 1u8; }
            line.len()
        }",
            "ranges are disjoint",
        );
    }

    #[test]
    fn mutable_slices_reserve_their_bytes_across_later_arguments_and_returns() {
        let template = "fn read(a: &mut [u8]) -> Bytes { &a[0..a.len()] }
            fn first(a: &mut [u8], b: Bytes) -> Unit {}
            fn second(b: Bytes, a: &mut [u8]) -> Unit {}
            fn byte(a: &mut [u8], b: u8) -> Unit {}
            fn test() -> Unit {
                let mut a = [0u8; 2];
                BODY
            }";
        for body in [
            "first(&mut a[0..1], &a[0..1]);",
            "second(&a[0..1], &mut a[0..1]);",
            "first(&mut a[0..1], read(&mut a[0..1]));",
            "byte(&mut a[0..1], a[0]);",
            "let old = &a[0..1]; byte(&mut a[0..1], old[0]);",
        ] {
            reject(&template.replace("BODY", body), "ranges are disjoint");
            let safe = body.replace("&mut a[0..1]", "&mut a[1..2]").replacen(
                "read(&mut a[1..2])",
                "read(&mut a[0..1])",
                1,
            );
            compile(&template.replace("BODY", &safe)).unwrap();
        }
        reject(
            &template.replace(
                "BODY",
                "let view = read(&mut a[0..1]); a[0] = 0u8; discard view.len();",
            ),
            "invalidate borrowed bytes",
        );
        reject(
            "fn read(a: &mut [u8]) -> Bytes { &a[0..a.len()] }
             fn bad() -> Bytes { let mut a = [0u8; 2]; read(&mut a[0..1]) }",
            "escape",
        );
    }

    #[test]
    fn mutable_slices_limit_each_host_request_and_propagate_failure() {
        struct Fail;
        impl io::Read for Fail {
            fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
                assert_eq!(data, b"R...");
                Err(io::ErrorKind::Other.into())
            }
        }
        let program = compile(include_str!("../tests/programs/split-input.alu")).unwrap();
        let mut output = vec![];
        assert_eq!(
            program.command(&[b"test"], &mut Fail, &mut output, &mut vec![], &mut System),
            Some(2)
        );
        assert_eq!(output, b".L.R....\n.R.R....\n");
    }
}

#[cfg(test)]
mod named {
    use crate::compiler::compile;

    #[test]
    fn named_slices_preserve_parent_and_grandparent_permissions() {
        let source = include_str!("../tests/programs/named-slices.alu");
        compile(source).unwrap();
        for bad in [
            include_str!("../tests/programs/named-slice-conflict.alu").to_owned(),
            source.replace("data[2] =", "data[1] ="),
            source.replace("data[2] =", "middle[0] ="),
            source.replace("data[0] =", "right[1] ="),
            source.replace("data[0] =", "middle[3] ="),
            source.replace("data[0] =", "data[3] ="),
            source.replace("data[0] =", "data[4] ="),
            source
                .replace(
                    "data[0] =",
                    "let derived = &result[0..result.len()]; data[4] =",
                )
                .replace("line(result)", "line(derived)"),
            source.replace(
                "right[1] =",
                "let mut extra = [0u8; 1]; mark(middle, &mut extra); right[1] =",
            ),
        ] {
            let error = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(
                error.message.contains("invalidate borrowed bytes"),
                "{error:?}"
            );
        }
        let twice = source.replace("mark(left, right)", "mark(left, left)");
        assert!(
            compile(&twice)
                .err()
                .unwrap()
                .message
                .contains("already borrowed")
        );
    }

    #[test]
    fn named_slices_cannot_hide_a_handler_capture_or_escape_a_local_array() {
        let capture = "effect Write { fn put(x: u8) -> Unit; }
            handler Save(dst: &mut [u8]) implements Write {
                fn put(x: u8) -> Unit { if dst.len() > 0 { dst[0] = x; } }
            }
            fn test() -> Unit {
                let mut data = [0u8; 3];
                let mid = &mut data[1..2];
                handle Write.put(data[1]) with Save(&mut mid);
            }";
        let error = compile(capture).err().unwrap();
        assert!(
            error.message.contains("already mutably borrowed"),
            "{error:?}"
        );
        compile(&capture.replace("put(data[1])", "put(b'x')")).unwrap();
        let escape = "fn bad() -> Bytes {
            let mut local = [0u8; 1];
            let one = &mut local[0..1];
            &one[0..1]
        }";
        assert!(compile(escape).err().unwrap().message.contains("escape"));
    }
}
