use crate::data::{Binary, Body, ByteIndex, Conversion, Instruction, Op, Ty};

pub const DECREASE: &str =
    "cannot prove recursive calls decrease the unsigned counters in declaration order";

pub fn requirement(body: &Body, inst: &Instruction) -> Option<&'static str> {
    let dest = body.locals[inst.dest].0;
    match &inst.op {
        Op::Convert(Conversion::ToInt, _) => Some("cannot prove the `toInt` argument fits Int"),
        Op::Bits(crate::data::Bits::Left | crate::data::Bits::Right, ..) => {
            Some("cannot prove the shift count is less than the operand width")
        }
        Op::CheckProgress(_) => Some("cannot prove loop progress on every back edge"),
        Op::CheckDecrease(_) => Some(DECREASE),
        Op::CheckLimit(..) => Some("cannot prove the required count bound"),
        Op::CheckRead(..) => Some("cannot prove the read count fits the destination"),
        Op::Slice(..) => Some("cannot prove the slice range is ordered and within the array"),
        Op::ByteRef(_, ByteIndex::First) => {
            Some("cannot prove the view is nonempty for `.ptr`, guard the borrow with `.len() > 0`")
        }
        Op::Index(..) if matches!(dest, Ty::Record(_) | Ty::Parameter(_)) => {
            Some("cannot prove the record index is below the slice length")
        }
        Op::Store(owner, ..) if body.sequence_owner(*owner).is_some() => {
            Some("cannot prove the record index is below the initialized Sequence length")
        }
        Op::Index(..) | Op::ByteRef(..) | Op::Store(..) => {
            Some("cannot prove the byte index is below the slice length")
        }
        Op::Binary(Binary::Div | Binary::Rem, ..) => Some("cannot prove the divisor is nonzero"),
        Op::Binary(Binary::Mul, ..) => Some(match dest {
            Ty::U8 => "cannot prove the product fits u8",
            Ty::U32 => "cannot prove the product fits u32",
            Ty::U64 => "cannot prove the product fits u64",
            Ty::Usize => "cannot prove the product fits usize",
            _ => unreachable!("checked unsigned operands"),
        }),
        Op::Binary(Binary::Add, ..) => Some(match dest {
            Ty::U32 => "cannot prove the sum fits u32",
            Ty::U64 => "cannot prove the sum fits u64",
            _ => "cannot prove the sum fits usize",
        }),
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

#[cfg(test)]
mod fixed_width {
    use crate::compiler::compile;

    #[test]
    fn arithmetic_checks_every_intermediate_against_the_destination_width() {
        for (width, max) in [("u32", u64::from(u32::MAX)), ("u64", u64::MAX)] {
            let code = format!(
                "fn next(n: {width}) -> {width} {{
                if n < {max} {{ return n + 1; }}
                n
            }}"
            );
            compile(&code).unwrap();
            let limit = format!("cannot prove the sum fits {width}");
            for bad in [
                code.replace("n <", "n <="),
                code.replace("n + 1", "n + 2 - 1"),
                format!("fn bad() -> {width} {{ {max} + 1 }}"),
            ] {
                let err = compile(&bad)
                    .err()
                    .unwrap_or_else(|| panic!("accepted {bad}"));
                assert_eq!(err.message, limit);
            }
            let countdown = format!(
                "fn down(n: {width}) -> {width} {{
                let mut i = n;
                while i > 0 {{ i = i - 1; }}
                i
            }}"
            );
            compile(&countdown).unwrap();
            let err = compile(&countdown.replace("i - 1", "i")).err().unwrap();
            assert!(err.message.contains("loop progress"), "{err:?}");
        }
    }

    #[test]
    fn refinements_keep_the_width_across_calls_and_mutable_bound_snapshots() {
        let src = "
            type Below(n: u32) = { x: u32 | x < n };
            fn less(x: u32, y: Below(x)) -> Below(x) { y }
            fn test(n: u32) -> u32 {
                if n == 0 { return 0; }
                let mut limit = n;
                let saved: Below(limit) = n - 1;
                limit = 0;
                less(n, saved)
            }";
        compile(src).unwrap();
        for (bad, expected) in [
            (
                src.replace("less(n, saved)", "less(limit, saved)"),
                "required count bound",
            ),
            (
                src.replace("let mut limit = n", "let mut limit: u64 = 9"),
                "expected a u32 limit",
            ),
            (
                src.replace("Below(limit)", "Below(4294967296)"),
                "literal does not fit u32",
            ),
            (
                src.replace("Below(limit)", "Below(length(n))"),
                "expected a u32 limit",
            ),
            (src.replace("n - 1", "n - 1u64"), "expected u32, found u64"),
        ] {
            let err = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(err.message.contains(expected), "{err:?}");
        }
    }
}
