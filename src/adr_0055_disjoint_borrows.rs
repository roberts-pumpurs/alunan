use crate::data::{ByteIndex, LocalId};
use z3::ast::{Bool, Int};

// Offsets are relative to the original array. Keep the individual
// terms so nested views never require a runtime address comparison.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Region {
    exact: bool,
    offsets: Vec<LocalId>,
    start: ByteIndex,
    end: Option<LocalId>,
}

impl Region {
    pub fn new(start: LocalId, end: LocalId) -> Self {
        Self {
            exact: true,
            offsets: Vec::new(),
            start: ByteIndex::At(start),
            end: Some(end),
        }
    }

    pub fn byte(index: ByteIndex) -> Self {
        Self {
            exact: true,
            offsets: vec![],
            start: index,
            end: None,
        }
    }

    pub fn element(&self, index: ByteIndex) -> Self {
        if !self.exact {
            return self.clone();
        }
        self.child(Self::byte(index))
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
        self.child(Self::new(start, end))
    }

    fn child(&self, mut region: Self) -> Self {
        region.offsets = self.offsets.clone();
        if let ByteIndex::At(start) = self.start {
            region.offsets.push(start);
        }
        region
    }

    pub fn inputs(&self, ids: &mut Vec<LocalId>) {
        ids.extend(&self.offsets);
        if let ByteIndex::At(id) = self.start {
            ids.push(id);
        }
        ids.extend(self.end);
    }

    fn bounds(&self, term: &mut impl FnMut(LocalId) -> Int) -> (Int, Int) {
        let offset = self
            .offsets
            .iter()
            .fold(Int::from_i64(0), |sum, &id| sum + term(id));
        let start = &offset + position(self.start, term);
        let end = match self.end {
            Some(id) => offset + term(id),
            None => &start + 1,
        };
        (start, end)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Write {
    Byte(ByteIndex),
    Slice(Region),
    Whole,
}

fn position(index: ByteIndex, term: &mut impl FnMut(LocalId) -> Int) -> Int {
    match index {
        ByteIndex::First => Int::from_i64(0),
        ByteIndex::At(i) => term(i),
    }
}

impl Write {
    pub fn inputs(&self, ids: &mut Vec<LocalId>) {
        match self {
            Self::Byte(ByteIndex::At(id)) => ids.push(*id),
            Self::Slice(region) => region.inputs(ids),
            Self::Byte(ByteIndex::First) | Self::Whole => {}
        }
    }

    pub fn overlaps(&self, region: &Region, mut term: impl FnMut(LocalId) -> Int) -> Bool {
        let (a, b) = region.bounds(&mut term);
        match self {
            Self::Byte(id) => {
                let i = position(*id, &mut term);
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

#[cfg(test)]
mod elements {
    use crate::compiler::compile;

    #[test]
    fn byte_reference_checks_each_borrow_and_all_uses_of_the_parent() {
        let good = include_str!("../tests/programs/byte-swap.alu");
        compile(good).unwrap();
        let bad = include_str!("../tests/programs/byte-alias.alu");
        compile(&bad.replace("j < data.len()", "j < data.len() && i != j")).unwrap();
        for (src, reason) in [
            (bad.to_string(), "ranges are disjoint"),
            (good.replace(" && i != j", ""), "ranges are disjoint"),
            (
                good.replace("i < data.len()", "i <= data.len()"),
                "byte index",
            ),
            (
                good.replace("swap(a, b);", "swap(a, a);"),
                "already borrowed",
            ),
            (
                good.replace("swap(a, b);", "data[i] = b'x'; swap(a, b);"),
                "invalidate borrowed bytes",
            ),
            (
                good.replace("swap(a, b);", "discard data[i]; swap(a, b);"),
                "invalidate borrowed bytes",
            ),
            (
                "fn bad() -> Unit { let data = [0u8; 1]; let first = &mut data[0]; }".into(),
                "requires a mutable byte array",
            ),
            (good.replace("let old = a.*", "let old = a"), "use `.*`"),
            (good.replace("a.* = b.*", "a = b.*"), "use `a.* = value`"),
            (good.replace("a.* = b.*", "a.* = 999"), "expected u8"),
            (
                good.replace("a.* == b.*", "a.* = 1u8; true"),
                "requires an exclusive",
            ),
            (
                good.replace("swap(&mut data[3]", "swap(&data[3]"),
                "expected &mut u8, found &u8",
            ),
        ] {
            let error = compile(&src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn byte_references_track_offsets_through_aliases_and_buffer_views() {
        let src = "fn f() -> u8 {
            let mut array = [0u8; 4];
            let sub = &mut array[1..4];
            let byte = &mut sub[1];
            array[1] = b'x';
            byte.* = 0u8;
            byte.*
        }";
        compile(src).unwrap();
        let err = compile(&src.replace("array[1] =", "array[2] ="))
            .err()
            .unwrap();
        assert!(err.message.contains("ranges are disjoint"), "{err:?}");
        let stale = "fn f<A>(b: &mut Buffer<A>) -> Unit {
            let line = b.bytes();
            if line.len() > 0 {
                let first = &line[0];
                b.clear();
                discard first.*;
            }
        }";
        let err = compile(stale).err().unwrap();
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
    }
}

#[cfg(test)]
mod first_byte {
    use crate::compiler::compile;

    #[test]
    fn byte_reference_ptr_preserves_access_length_and_original_offset() {
        let good = include_str!("../tests/programs/first-byte.alu");
        compile(good).unwrap();
        for (src, reason) in [
            (good.replace(" && src.len() > 0", ""), "nonempty"),
            (good.replace("dst.len() > 0 && ", ""), "nonempty"),
            (good.replace("p.* = q.*", "q.* = p.*"), "requires an exclusive"),
            (good.replace("data[3] = b'D'", "data[2] = b'D'"), "ranges are disjoint"),
            (good.replace("data[3] = b'D'", "tail[0] = b'D'"), "ranges are disjoint"),
            (good.replace("let saved = tail.ptr", "let saved = tail.ptr.*"), "expected a byte reference"),
            (good.replace("tail.ptr.* = b'C'", "tail.ptr = b'C'"), "use `.ptr.* = value`"),
            (good.replace("data[4] = saved.*", "data[4] = saved"), "use `.*`"),
            ("fn f() -> u8 { b\"\".ptr.* }".into(), "nonempty"),
            ("fn f() -> Unit { let a = [0u8; 1]; a.ptr.* = b'x'; }".into(), "requires an exclusive"),
            ("fn f() -> u8 { let a = [0u8; 1]; let empty = &a[1..1]; let unused = empty.ptr; 0u8 }".into(), "nonempty"),
        ] {
            let error = compile(&src).err().unwrap_or_else(|| panic!("accepted {src}"));
            assert!(error.message.contains(reason), "{error:?} expected {reason}");
        }
    }
}

#[cfg(test)]
#[path = "../tests/support/nested_ranges.rs"]
mod nested_ranges;

#[test]
fn ownership_model_checks_writes_against_the_bytes_of_a_nested_alias() {
    use crate::{allocation::System, compiler::compile};
    let mut rejected = 0;
    let (source, expected) = nested_ranges::suite(|source, index| {
        let err = compile(source)
            .err()
            .unwrap_or_else(|| panic!("accepted {source}"));
        assert!(
            err.message.contains("ranges are disjoint"),
            "{source}\n{err:?}"
        );
        assert_eq!(&source[err.span], format!("data[{index}]"));
        rejected += 1;
    });
    let program =
        compile(&source).unwrap_or_else(|e| panic!("{}", e.render("ranges.alu", &source)));
    let mut out = vec![];
    let status = program.command(
        &[b"test"],
        &mut std::io::empty(),
        &mut out,
        &mut vec![],
        &mut System,
    );
    assert_eq!(status, Some(0));
    assert_eq!(String::from_utf8(out).unwrap(), expected);
    println!(
        "{rejected} rejected, {} valid nested aliases",
        expected.lines().count() / 2
    );
}
