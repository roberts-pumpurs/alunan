use crate::data::{Block, BlockId, Exit, LocalId, Op};
use std::collections::BTreeMap;

// A conjunction of necessary conditions. Keep only the common facts
// when paths join, so the analysis never enumerates Boolean assignments.
#[derive(Clone, Default)]
pub struct Conditions(BTreeMap<LocalId, bool>);

impl Conditions {
    pub fn get(&self, id: LocalId) -> Option<bool> {
        self.0.get(&id).copied()
    }

    pub fn forget(&mut self, local: LocalId) {
        self.0.remove(&local);
    }

    pub fn merge(&mut self, other: &Self) -> bool {
        let old = self.0.len();
        self.0.retain(|id, value| other.0.get(id) == Some(value));
        old != self.0.len()
    }

    pub fn assume(&mut self, (test, value): (LocalId, bool)) -> bool {
        self.0.insert(test, value).is_none_or(|old| old == value)
    }
}

// Immutable names lower directly to their local slot. Mutable reads
// get fresh snapshots. Never equate two snapshots by spelling.
pub fn choice(block: &Block, next: BlockId) -> Option<(LocalId, bool)> {
    let Exit::Branch { mut test, yes, no } = block.exit else {
        return None;
    };
    if yes == no {
        return None;
    }
    let mut positive = next == yes;
    for inst in block.instructions.iter().rev() {
        if inst.dest == test {
            let Op::Not(inner) = inst.op else {
                break;
            };
            test = inner;
            positive = !positive;
        }
    }
    Some((test, positive))
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    const VALID: &str = include_str!("../tests/programs/conditional-borrow.alu");
    const CONFLICT: &str = include_str!("../tests/programs/conditional-conflict.alu");

    fn invalid(source: &str) {
        let err = compile(source).err().expect("missed a conflict");
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
    }

    #[test]
    fn both_branches_keep_only_the_selected_source_and_derived_views() {
        compile(VALID).unwrap();
        compile(&CONFLICT.replace("if takeLeft { left.clear()", "if !takeLeft { left.clear()"))
            .unwrap();
        compile(&CONFLICT.replace("left.clear()", "right.clear()")).unwrap();
        invalid(CONFLICT);
        invalid(&VALID.replace("right[0] =", "left[0] ="));
        invalid(&VALID.replace("left[0] =", "right[0] ="));
        invalid(&VALID.replace(
            "if takeLeft {\n        right",
            "if args.len() > 2 {\n        right",
        ));
        invalid(
            &VALID
                .replace("let takeLeft", "let mut takeLeft")
                .replace("    if takeLeft", "    takeLeft = !takeLeft; if takeLeft"),
        );
    }

    #[test]
    fn conflict_ends_only_on_paths_that_exclude_the_write() {
        let source = "fn read<A>(b: &mut Buffer<A>, clear: Bool) -> Unit {
            let view = b.bytes();
            if clear { b.clear(); }
            if !clear { discard view.len(); }
        }";
        compile(source).unwrap();
        invalid(&source.replace("!clear", "clear"));
        invalid(&source.replace("if !clear", "b.clear(); if !clear"));
    }

    #[test]
    fn repeated_loop_test_gets_a_new_value_on_each_iteration() {
        let source = "fn read<A>(b: &mut Buffer<A>) -> Unit {
            let view = b.bytes();
            let mut i = 0;
            while i < 2 {
                let clear = i == 0;
                if clear { b.clear(); } else { discard view.len(); }
                i += 1;
            }
        }";
        invalid(source);
        let fresh = source
            .replace("let view = b.bytes();", "")
            .replace("let clear =", "let view = b.bytes(); let clear =");
        compile(&fresh).unwrap();
    }
}

#[cfg(test)]
mod field_loans {
    use crate::compiler::compile;

    #[test]
    fn conditional_fields_check_the_binding_used_by_the_final_read() {
        let source = include_str!("../tests/programs/field-choice.alu");
        compile(source).unwrap();
        for code in [
            source.replace("if !take", "if take"),
            source.replace("if !take", "if row.active"),
            source
                .replace("if take {", "let mut again = take; if again {")
                .replace("if !take", "again = !take; if !again"),
        ] {
            let error = compile(&code).err().unwrap();
            assert!(
                error.message.contains("conflicting borrow of field `n`"),
                "{error:?}"
            );
        }
    }

    #[test]
    fn conditional_fields_exclude_only_proven_disjoint_numeric_guards() {
        let source = "
            struct Row { n: usize }
            fn reset(x: Row only { &mut n }) -> Unit { x.n = 0; }
            fn test(i: usize, j: usize) -> usize {
                let mut row = Row { n: 1 };
                let saved = &row.n;
                if i < j { reset(&mut row); }
                if i >= j { return saved.*; }
                0
            }";
        compile(source).unwrap();
        let err = compile(&source.replace("i >= j", "i <= j")).err().unwrap();
        assert!(
            err.message.contains("conflicting borrow") && err.message.contains("guards overlap"),
            "{err:?}"
        );
    }
}

#[cfg(test)]
mod byte_choices {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../tests/programs/byte-choice.alu");

    #[test]
    fn byte_choice_considers_the_selected_byte_on_each_guarded_path() {
        for p in [
            "if first { data.ptr } else { &mut data[1] }",
            "match first { false => &mut data[1], true => data.ptr }",
        ] {
            for q in [
                "match first { true => &data[0], false => &data[1] }",
                "if !first { &data[1] } else { &data[0] }",
            ] {
                let source = SOURCE
                    .replace("if first { data.ptr } else { &mut data[1] }", p)
                    .replace("match first { true => &data[0], false => &data[1] }", q);
                compile(&source).unwrap();
                for (write, invalid) in [
                    ("data[1] = b'R'", "data[0] = b'R'"),
                    ("data[0] = b'L'", "data[1] = b'L'"),
                    ("data[1] = b'Y'", "data[0] = b'Y'"),
                    ("data[0] = b'Z'", "data[1] = b'Z'"),
                ] {
                    let bad = source.replace(write, invalid);
                    let error = compile(&bad)
                        .err()
                        .unwrap_or_else(|| panic!("accepted {bad}"));
                    assert!(error.message.contains("ranges are disjoint"), "{error:?}");
                    assert!(invalid.starts_with(&bad[error.span]));
                }
            }
        }
    }

    #[test]
    fn byte_choice_rejects_escape_mixed_permissions_and_implicit_copies() {
        for (src, reason) in [
            (
                SOURCE.replace("data.ptr", "let mut temp = [0u8; 1]; temp.ptr"),
                "outlive the array",
            ),
            (SOURCE.replace("&mut data[1]", "&data[1]"), "same type"),
            (SOURCE.replace("&data[0]", "&mut data[0]"), "same type"),
            (
                SOURCE.replace("return q.*", "q.* = b'z'; return q.*"),
                "requires an exclusive",
            ),
            (
                SOURCE
                    .replace("let p =", "let x = data.ptr; let p =")
                    .replace("first { data.ptr", "first { x"),
                "use `.*`",
            ),
            (
                SOURCE.replace("data.len() >= 2", "data.len() >= 1"),
                "byte index",
            ),
            (
                SOURCE.replace("if first { data[1]", "if data.len() > 2 { data[1]"),
                "ranges are disjoint",
            ),
        ] {
            let error = compile(&src)
                .err()
                .unwrap_or_else(|| panic!("accepted {src}"));
            assert!(error.message.contains(reason), "{src}: {error:?}");
        }
    }
}
