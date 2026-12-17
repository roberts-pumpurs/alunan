use crate::{
    aliases::Aliases,
    data::{Body, Instruction, LocalId, Op, Place, Span, Ty},
    ownership::{Access, Loan},
};
use std::cell::RefCell;

#[derive(Clone)]
pub struct Field {
    pub name: (String, Span),
    pub access: Access,
    pub lifetime: Option<(String, Span)>,
}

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
pub struct Held {
    loans: la_arena::ArenaMap<LocalId, (LocalId, Loan)>,
    via: la_arena::ArenaMap<LocalId, Vec<LocalId>>,
    // The local for a borrowed remainder groups existing field references.
    // Only the fields actually passed to a call need to stay live.
    groups: la_arena::ArenaMap<LocalId, (LocalId, Vec<LocalId>)>,
}

impl Held {
    pub fn insert(&mut self, alias: LocalId, parent: LocalId, loan: Loan) {
        self.loans.insert(alias, (parent, loan));
    }
    pub fn get(&self, local: LocalId) -> Option<&Loan> {
        self.loans.get(local).map(|(_, loan)| loan)
    }
    pub fn via(&self, dest: LocalId) -> &[LocalId] {
        self.via.get(dest).map_or(&[], Vec::as_slice)
    }
    pub fn root(&self, local: LocalId) -> LocalId {
        if let Some((root, _)) = self.groups.get(local) {
            return *root;
        }
        self.get(local).map_or(local, |loan| loan.place.local)
    }

    pub fn group(&mut self, local: LocalId, input: LocalId, fields: Vec<LocalId>) {
        self.groups.insert(local, (self.root(input), fields));
    }

    pub fn groups(&self) -> impl Iterator<Item = LocalId> + '_ {
        self.groups.iter().map(|(id, _)| id)
    }

    pub fn project(&self, local: LocalId, field: usize) -> (LocalId, usize) {
        if let Some((_, fields)) = self.groups.get(local) {
            let alias = fields[field];
            (alias, self.loans[alias].1.place.field.unwrap())
        } else {
            (local, field)
        }
    }

    pub fn field(&self, local: LocalId, field: usize) -> Place {
        let (alias, index) = self.project(local, field);
        Place::field(self.root(alias), index)
    }

    // Reading through a reborrow is also a use of its parent. The
    // reverse is not true while the reborrow still needs the field.
    fn through(&self, mut via: LocalId, other: LocalId) -> bool {
        while let Some((parent, _)) = self.loans.get(via) {
            if via == other {
                return true;
            }
            via = *parent;
        }
        false
    }

    pub fn resolve(mut self, body: &mut Body) {
        if self.loans.iter().next().is_none() && self.groups.iter().next().is_none() {
            return;
        }
        for inst in body.blocks.values_mut().flat_map(|b| &mut b.instructions) {
            match &mut inst.op {
                Op::Swap(places) => {
                    let mut via = Vec::new();
                    for place in places {
                        if self.get(place.local).is_some() {
                            via.push(place.local);
                            place.local = self.root(place.local);
                        }
                    }
                    if !via.is_empty() {
                        self.via.insert(inst.dest, via);
                    }
                }
                Op::LendFields(src, indices) if self.groups.get(*src).is_some() => {
                    let mut via = Vec::with_capacity(indices.len());
                    for index in indices {
                        let (alias, field) = self.project(*src, *index);
                        via.push(alias);
                        *index = field;
                    }
                    self.via.insert(inst.dest, via);
                    *src = self.root(*src);
                }
                Op::BorrowPlace(src)
                | Op::FieldAddress(src, _)
                | Op::Copy(src)
                | Op::Clear(Place {
                    local: src,
                    field: Some(_),
                })
                | Op::Append {
                    buffer:
                        Place {
                            local: src,
                            field: Some(_),
                        },
                    ..
                }
                | Op::Part(src, _)
                | Op::FieldView(src, _)
                | Op::Field(src, _)
                | Op::StoreField(src, _, _)
                | Op::LendFields(src, _)
                    if self.get(*src).is_some() =>
                {
                    self.via.insert(inst.dest, vec![*src]);
                    *src = self.root(*src);
                }
                _ => {}
            }
        }
        body.held = self;
    }

    pub fn event(
        &self,
        body: &Body,
        aliases: &Aliases,
        inst: &Instruction,
        view: LocalId,
        loan: &Loan,
    ) -> Event {
        for &via in self.via(inst.dest) {
            if via == view {
                return Event::Use;
            }
            if self.through(via, view) {
                return Event::None;
            }
        }
        if self.conflicts(body, aliases, inst, loan) {
            Event::Conflict
        } else {
            Event::None
        }
    }

    pub fn conflicts(
        &self,
        body: &Body,
        aliases: &Aliases,
        inst: &Instruction,
        loan: &Loan,
    ) -> bool {
        let target = body.locals[inst.dest].0;
        let access = |i| aliases.writes.access(target.writes(), i);
        match &inst.op {
            Op::BorrowPlace(_) => {
                let other = self.get(inst.dest).unwrap();
                loan.conflicts(other.place, other.access)
            }
            Op::FieldView(src, i) | Op::Field(src, i) | Op::Part(src, i) => {
                loan.conflicts(Place::field(*src, *i), Access::Shared)
            }
            Op::Swap(places) => places.iter().any(|&p| loan.conflicts(p, Access::Exclusive)),
            Op::Clear(place) | Op::Append { buffer: place, .. } => {
                loan.conflicts(*place, Access::Exclusive)
            }
            Op::FieldAddress(src, i) if matches!(target, Ty::SelfRef(_, Some(_))) => {
                loan.conflicts(Place::field(*src, *i), Access::Exclusive)
            }
            Op::StoreField(src, i, _) => loan.conflicts(Place::field(*src, *i), Access::Exclusive),
            Op::Take(src) => loan.conflicts(Place::whole(*src), Access::Exclusive),
            Op::Copy(src) if let Ty::SelfRef(record, _) = target => {
                (0..record.width).any(|i| loan.conflicts(Place::field(*src, i), access(i)))
            }
            Op::Copy(src) if let Ty::Receiver(_, _, access) = target => {
                loan.conflicts(Place::whole(*src), access)
            }
            Op::Copy(src) => loan.conflicts(Place::whole(*src), Access::Shared),
            Op::LendFields(src, indices) => indices
                .iter()
                .enumerate()
                .any(|(i, &j)| loan.conflicts(Place::field(*src, j), access(i))),
            _ => false,
        }
    }
}

pub enum Event {
    None,
    Use,
    Conflict,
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

#[cfg(test)]
mod borrowed_remainders {
    use crate::compiler::compile;

    #[test]
    fn each_projection_checks_the_original_field_through_calls_and_reborrows() {
        let fields = ["first", "middle", "last"];
        for removed in fields {
            for kept in fields.into_iter().filter(|&f| f != removed) {
                for changed in fields {
                    for mode in ["&", "&mut "] {
                        for read in [
                            format!("discard rest.{kept};"),
                            format!("let saved = &rest.{kept}; discard saved.*;"),
                            "inspect(&rest);".to_string(),
                            "rest.inspect();".to_string(),
                        ] {
                            let source = format!("
                                struct Row {{ first: usize, middle: usize, last: usize }}
                                impl Row {{ fn inspect(self only {{ &{kept} }}) -> Unit {{ discard self.{kept}; }} }}
                                fn inspect(row: Row only {{ &{kept} }}) -> Unit {{ discard row.{kept}; }}
                                fn test() -> Unit {{
                                    let mut row = Row {{ first: 1, middle: 2, last: 3 }};
                                    let {{ {removed}, ..rest }} = {mode}row;
                                    row.{changed} = 4;
                                    {read}
                                }}");
                            let result = compile(&source);
                            if changed == kept {
                                let error = result.err().unwrap();
                                assert!(
                                    error.message.contains(&format!("field `{kept}`")),
                                    "{source} {error:?}"
                                );
                                assert_eq!(&source[error.span], format!("row.{changed}"));
                            } else {
                                result.unwrap_or_else(|e| panic!("{source} {e:?}"));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_remainder_cannot_supply_an_identity_hidden_by_the_incoming_permission() {
        let source = "
            struct State<A> { count: usize, data: Buffer<A>, ready: Bool }
            fn update<S>(state: State<S> only { &mut count, &mut data }, pool: &mut Allocator<S>) -> Unit needs Alloc<S>, Free<S> {
                let { count, ..rest } = &mut state;
                discard appendGrowing(&mut rest.data, b\"data\", pool);
            }";
        compile(source).unwrap();
        let err = compile(&source.replace("State<S> only", "State only"))
            .err()
            .unwrap();
        assert!(err.message.contains("named allocator identity"), "{err:?}");
    }
}
