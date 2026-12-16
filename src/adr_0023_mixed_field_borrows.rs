use crate::{
    data::{Span, Ty},
    ownership::Access,
};
use std::cell::RefCell;

pub type Field = ((String, Span), Access);

// Indices are relative to the selected fields in declaration order.
// Equal lists share a signature and native layout regardless of spelling.
#[derive(Default)]
pub struct WriteSets(RefCell<Vec<Vec<usize>>>);

impl WriteSets {
    pub fn intern(&self, indices: Vec<usize>) -> Option<usize> {
        if indices.is_empty() {
            return None;
        }
        let mut sets = self.0.borrow_mut();
        if let Some(i) = sets.iter().position(|s| s == &indices) {
            return Some(i);
        }
        let i = sets.len();
        sets.push(indices);
        Some(i)
    }

    pub fn access(&self, writes: Option<usize>, index: usize) -> Access {
        if writes.is_some_and(|id| self.0.borrow()[id].contains(&index)) {
            Access::Exclusive
        } else {
            Access::Shared
        }
    }
}

impl Ty {
    pub fn writes(self) -> Option<usize> {
        match self {
            Self::Fields(_, writes) | Self::SelfRef(_, writes) => writes,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn mixed_field_borrows_allow_overlap_only_for_shared_access() {
        let template = "
            struct Row { a: usize, b: usize }
            type First = Row only { LEFT };
            type Second = Row only { RIGHT };
            fn visit(x: First, y: Second) -> Unit {}
            impl Row { fn combine(self: First, y: Second) -> Unit {} }
            fn test() -> Unit {
                let mut row = Row { a: 0, b: 1 };
                CALL
            }";
        for a in ["&", "&mut "] {
            for b in ["&", "&mut "] {
                for field in ["a", "b"] {
                    for call in [
                        format!("visit({a}row, {b}row);"),
                        format!("row.combine({b}row);"),
                    ] {
                        let src = template
                            .replace("LEFT", &format!("{a}a"))
                            .replace("RIGHT", &format!("{b}{field}"))
                            .replace("CALL", &call);
                        let result = compile(&src);
                        if field == "a" && (a != "&" || b != "&") {
                            let err = result.err().unwrap();
                            assert!(err.message.contains("already borrowed"), "{err:?}");
                        } else {
                            result.unwrap();
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn mixed_field_borrows_keep_guards_only_for_unmodified_fields() {
        let src = include_str!("../tests/programs/mixed-stale.alu");
        for call in ["cursor.skip();", "cursor.next = 2;", "cursor.next += 1;"] {
            let code = src.replace("cursor.skip();", call);
            let err = compile(&code).err().unwrap();
            assert!(err.message.contains("byte index"), "{err:?}");
        }
        compile(
            &src.replace("&mut next", "&mut active")
                .replace("self.next = 2", "self.active = false"),
        )
        .unwrap();
        compile(&src.replace("cursor.skip();", "cursor.next = 0;")).unwrap();
    }

    #[test]
    fn mixed_field_borrows_reject_catching_a_mutating_validator() {
        let src = "
            struct Cursor { next: usize, active: Bool }
            fn change(row: Cursor only { &mut next }) -> Unit needs Panic {
                row.next = 2;
                panic(PanicInfo(1));
            }
            fn run() -> Unit {
                let mut row = Cursor { next: 0, active: true };
                discard handle change(&mut row) with CatchPanic;
            }";
        let err = compile(src).err().unwrap();
        assert!(err.message.contains("read-only validator"), "{err:?}");
    }
}
