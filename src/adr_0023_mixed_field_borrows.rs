use crate::{
    aliases::Aliases,
    data::{BlockId, Body, LocalId, Op, Place, Span, Ty},
    diagnostic::{Error, Result},
    ownership::{Access, Loan},
};
use std::{cell::RefCell, collections::BTreeMap};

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

// A named borrow never changes its target. Keep the name until its
// last use has been checked, then access the original slot directly.
#[derive(Default)]
pub struct Held(la_arena::ArenaMap<LocalId, (LocalId, Loan)>);

impl Held {
    pub fn insert(&mut self, alias: LocalId, parent: LocalId, loan: Loan) {
        self.0.insert(alias, (parent, loan));
    }
    pub fn get(&self, local: LocalId) -> Option<&Loan> {
        self.0.get(local).map(|(_, loan)| loan)
    }
    pub fn root(&self, local: LocalId) -> LocalId {
        self.get(local).map_or(local, |loan| loan.place.local)
    }

    // Reading through a reborrow is also a use of its parent. The
    // reverse is not true while the reborrow still needs the field.
    fn through(&self, mut via: LocalId, other: LocalId) -> bool {
        while let Some((parent, _)) = self.0.get(via) {
            if via == other {
                return true;
            }
            via = *parent;
        }
        false
    }

    pub fn check(&self, body: &mut Body, aliases: &Aliases) -> Result<()> {
        if self.0.iter().next().is_none() {
            return Ok(());
        }
        let mut incoming = la_arena::ArenaMap::<BlockId, BTreeMap<LocalId, Span>>::new();
        // Liveness grows at joins and loop heads. The use span records
        // one witness for the diagnostic, independent of the set size.
        loop {
            let mut changed = false;
            for (id, block) in body.blocks.iter().rev() {
                let mut live = BTreeMap::new();
                for next in block.exit.successors() {
                    if let Some(after) = incoming.get(next) {
                        live.extend(after.clone());
                    }
                }
                for inst in block.instructions.iter().rev() {
                    live.remove(&inst.dest);
                    let mut access = |place: Place, mode: Access| -> Result<()> {
                        let via = place.local;
                        let place = Place {
                            local: self.root(via),
                            ..place
                        };
                        for (&other, site) in &live {
                            if self.through(via, other) {
                                continue;
                            }
                            let loan = &self.0[other].1;
                            if loan.conflicts(place, mode) {
                                let field = place.field.or(loan.place.field);
                                let name = if let Some(i) = field {
                                    let r = body.locals[place.local].0.record().unwrap();
                                    format!("field `{}`", aliases.records.get(r).fields[i].name)
                                } else {
                                    "the whole struct".to_owned()
                                };
                                return Err(Error::new(
                                    inst.span.clone(),
                                    format!("conflicting borrow of {name}"),
                                )
                                .related(loan.span.clone(), "borrow starts here")
                                .related(site.clone(), "this use still needs the borrow"));
                            }
                        }
                        if self.0.get(via).is_some() {
                            live.insert(via, inst.span.clone());
                        }
                        Ok(())
                    };
                    let target = body.locals[inst.dest].0;
                    match &inst.op {
                        Op::BorrowPlace(src) => {
                            let loan = &self.0[inst.dest].1;
                            access(
                                Place {
                                    local: *src,
                                    ..loan.place
                                },
                                loan.access,
                            )?;
                        }
                        Op::Field(src, i) => access(Place::field(*src, *i), Access::Shared)?,
                        Op::StoreField(src, i, _) => {
                            access(Place::field(*src, *i), Access::Exclusive)?
                        }
                        Op::Take(src) => access(Place::whole(*src), Access::Exclusive)?,
                        Op::Copy(src) if matches!(target, Ty::SelfRef(..)) => {
                            for i in 0..target.record().unwrap().width {
                                access(
                                    Place::field(*src, i),
                                    aliases.writes.access(target.writes(), i),
                                )?;
                            }
                        }
                        Op::Copy(src) => access(Place::whole(*src), Access::Shared)?,
                        Op::LendFields(src, indices) => {
                            for (i, &j) in indices.iter().enumerate() {
                                access(
                                    Place::field(*src, j),
                                    aliases.writes.access(target.writes(), i),
                                )?;
                            }
                        }
                        _ => {}
                    }
                }
                if incoming.get(id).map_or(0, BTreeMap::len) != live.len() {
                    incoming.insert(id, live);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for inst in body.blocks.values_mut().flat_map(|b| &mut b.instructions) {
            match &mut inst.op {
                Op::Copy(src)
                | Op::Field(src, _)
                | Op::StoreField(src, _, _)
                | Op::LendFields(src, _) => {
                    *src = self.root(*src);
                }
                _ => {}
            }
        }
        Ok(())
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

#[cfg(test)]
mod held_tests {
    use crate::compiler::compile;

    #[test]
    fn mixed_field_borrows_check_each_held_reference_at_both_calls() {
        let template = include_str!("../tests/programs/held-fields.alu")
            .split("    let line")
            .next()
            .unwrap();
        for call in ["row.visit();", "scan(&mut row);"] {
            for (borrow, ok) in [
                ("&row.pattern", true),
                ("&row.buffer", true),
                ("&mut row.file", true),
                ("&row.count", false),
                ("&mut row.buffer", false),
                ("&mut row.count", false),
            ] {
                let src = format!("{template} let held = {borrow}; {call} discard held.*; 0 }}");
                let result = compile(&src);
                if ok {
                    result.unwrap();
                } else {
                    let err = result.err().unwrap();
                    assert!(err.message.contains("conflicting borrow"), "{src} {err:?}");
                    compile(&format!(
                        "{template} let held = {borrow}; discard held.*; {call} 0 }}"
                    ))
                    .unwrap();
                }
            }
        }
    }

    #[test]
    fn mixed_field_borrows_follow_loop_back_edges_and_exits() {
        let src = "
            struct Row { count: usize }
            fn test() -> Unit {
                let mut row = Row { count: 1 };
                let n = &row.count;
                let mut i = 0;
                while i < 2 { discard n.*; row.count = i; i += 1; }
            }";
        let err = compile(src).err().unwrap();
        assert!(err.message.contains("conflicting borrow"), "{err:?}");
        compile(&src.replace("i += 1;", "break;")).unwrap();
    }
}
