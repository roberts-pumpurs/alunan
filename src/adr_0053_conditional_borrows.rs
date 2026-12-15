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
