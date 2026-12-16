use crate::data::{Binary, ByteIndex, Op};

pub fn requirement(op: &Op) -> Option<&'static str> {
    match op {
        Op::CheckProgress(_) => Some("cannot prove loop progress on every back edge"),
        Op::CheckDecrease(_) => {
            Some("cannot prove recursive calls decrease the usize arguments in declaration order")
        }
        Op::CheckLimit(..) => Some("cannot prove the required count bound"),
        Op::CheckRead(..) => Some("cannot prove the read count fits the destination"),
        Op::Slice(..) => Some("cannot prove the slice range is ordered and within the array"),
        Op::ByteRef(_, ByteIndex::First) => {
            Some("cannot prove the view is nonempty for `.ptr`, guard the borrow with `.len() > 0`")
        }
        Op::Index(..) | Op::ByteRef(..) | Op::Store(..) => {
            Some("cannot prove the byte index is below the slice length")
        }
        Op::Binary(Binary::Add, ..) => Some("cannot prove the sum fits usize"),
        Op::Binary(Binary::Sub, ..) => Some("cannot prove the subtraction stays nonnegative"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn arithmetic_uses_the_target_word_limit() {
        compile("fn two() -> usize { 1 + 1 }").unwrap();
        let max = usize::MAX;
        compile(&format!("fn fits() -> usize {{ {} + 1 }}", max - 1)).unwrap();
        assert!(compile(&format!("fn overflows() -> usize {{ {max} + 1 }}")).is_err());
    }
}

#[cfg(test)]
mod checked_offsets {
    use crate::compiler::compile;

    #[test]
    fn success_establishes_only_the_condition_that_was_checked() {
        let unsafe_index = include_str!("../tests/programs/unchecked-offset.alu");
        let err = compile(unsafe_index).err().unwrap();
        assert_eq!(&unsafe_index[err.span], "bytes[i]");
        assert!(err.message.contains("byte index"));
        compile(
            "fn sum(a: usize, b: usize) -> Result<usize, Overflow> {
            discard checkedAdd(a,b)?;
            Ok(a + b)
        }",
        )
        .unwrap();
        compile(
            "fn get(x: Bytes, i: usize) -> Result<u8, BoundsError> {
            discard getByte(x,i)?;
            Ok(x[i])
        }",
        )
        .unwrap();
        for src in [
            "fn get(x: Bytes, y: Bytes, i: usize) -> Result<u8, BoundsError> {
                discard getByte(x,i)?;
                Ok(y[i])
            }",
            "fn get(x: Bytes, i: usize) -> Result<u8, BoundsError> {
                discard getByte(x,i);
                Ok(x[i])
            }",
            "fn get(x: Bytes, i: usize) -> u8 { x[wrappingAdd(i,1)] }",
        ] {
            let err = compile(src).err().unwrap();
            assert!(err.message.contains("byte index"), "{err:?}");
        }
    }

    #[test]
    fn a_valid_final_value_cannot_hide_a_bad_intermediate_or_reversed_slice() {
        compile("fn end(x: Bytes) -> Bytes from x { &x[x.len()..x.len()] }").unwrap();
        for (src, site, reason) in [
            (
                "fn first(x: Bytes) -> Bytes from x { if x.len() < 2 { return x; } &x[2..1] }",
                "&x[2..1]",
                "slice range",
            ),
            (
                "fn offset(n: usize) -> usize { n + 1 - 1 }",
                "n + 1",
                "sum fits",
            ),
            (
                "fn offset(n: usize) -> usize { n - 1 + 1 }",
                "n - 1",
                "subtraction",
            ),
            (
                include_str!("../tests/programs/guarded-byte-past-end.alu"),
                "bytes[i]",
                "byte index",
            ),
        ] {
            let err = compile(src).err().unwrap();
            assert_eq!(&src[err.span.clone()], site, "{err:?}");
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn propagation_names_the_missing_member_of_the_union() {
        let src = include_str!("../tests/programs/checked-offsets.alu");
        compile(src).unwrap();
        let bad = format!(
            "{src}
            fn bad(x: Bytes) -> Result<u8, Overflow> {{ Ok(readAt(x, 0, 0)?) }}"
        );
        let err = compile(&bad).err().unwrap();
        assert_eq!(&bad[err.span], "?");
        assert_eq!(err.message, "cannot propagate BoundsError here");
    }

    #[test]
    fn fallible_access_cannot_read_invalidated_storage() {
        let bad = "fn read<A>(b: &mut Buffer<A>) -> Result<u8, BoundsError> {
            let view = b.bytes();
            b.clear();
            getByte(view,0)
        }";
        let err = compile(bad).err().unwrap();
        assert_eq!(&bad[err.span], "b.clear()");
        assert!(err.message.contains("invalidate borrowed bytes"));
    }

    #[test]
    fn map_err_keeps_the_checked_index_snapshot_until_success() {
        let source = r#"
            enum Issue { Index(BoundsError) }
            fn get(x: Bytes, i: usize) -> Result<u8, Issue> {
                let mut pos = i;
                let found = getByte(x,pos);
                discard (move found).mapErr(Issue.Index)?;
                Ok(x[pos])
            }
        "#;
        compile(source).unwrap();
        for bad in [
            source.replace(
                "discard (move found)",
                "pos = x.len(); discard (move found)",
            ),
            source.replace("Index)?;", "Index);"),
        ] {
            let err = compile(&bad).err().unwrap();
            assert!(err.message.contains("byte index"), "{err:?}");
        }
    }
}
