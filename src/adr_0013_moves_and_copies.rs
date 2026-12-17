use crate::{
    data::{BlockId, Body, LocalId, Op, ParameterType, Place, Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Expr, Kind},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArrayInit {
    Fill(u8),
    Copy(LocalId),
}

pub fn copy_array(body: &Body, id: LocalId, span: &Span) -> Result<Op> {
    for inst in body.blocks.values().flat_map(|b| &b.instructions) {
        if inst.dest == id
            && let Op::Array(_, n) = inst.op
        {
            return Ok(Op::Array(ArrayInit::Copy(id), n));
        }
    }
    let message = match body.locals[id].0 {
        Ty::Buffer(s) if s.view == crate::data::View::Text => {
            "cannot copy a String, use move to transfer ownership"
        }
        Ty::RustOwner(_) => "cannot copy a Rust owner, use move to transfer ownership",
        Ty::Arena => "cannot copy an arena, pass it with `&mut`",
        Ty::Capability(..) => "pass the borrowed capability directly",
        Ty::AppendDir(_) => "cannot copy a directory grant",
        Ty::OwnedFile(_) | Ty::AppendFile(_) => {
            "cannot copy an append handle, pass it by mutable borrow"
        }
        Ty::Buffer(_) | Ty::Allocator(_) => "cannot copy a buffer or allocator",
        Ty::Error(_) | Ty::BorrowedError(_) if body.success_enums.contains(&id) => {
            "cannot copy a payload enum, inspect it by reference"
        }
        Ty::Error(_) | Ty::BorrowedError(_) => "cannot copy an error, inspect it by reference",
        Ty::ByteArray => "cannot copy an exclusive reference to an array",
        _ => "copy requires a fixed byte array in this subset",
    };
    Err(Error::new(span.clone(), message))
}

pub fn check_copy(body: &Body, id: LocalId, name: &str, span: &Span) -> Result<()> {
    let message = match body.locals[id].0 {
        Ty::Receiver(..) | Ty::SelfRef(..) | Ty::Fields(..) => {
            "use the receiver through its declared methods"
        }
        Ty::Record(_) | Ty::Parameter(ParameterType::Copy(_)) => {
            "use move to transfer a struct or copy to duplicate a Copy value"
        }
        Ty::Error(_) => {
            let kind = if body.success_enums.contains(&id) {
                "enum"
            } else {
                "error"
            };
            return Err(Error::new(
                span.clone(),
                format!(
                    "transfer the {kind} with `move {name}` or inspect the {kind} with `match &{name}`"
                ),
            ));
        }
        Ty::BorrowedError(_) if body.success_enums.contains(&id) => {
            "cannot take ownership of a borrowed payload enum"
        }
        Ty::BorrowedError(_) => "cannot take ownership of a borrowed error",
        Ty::Union(_) => "use move to transfer a union or copy to duplicate it",
        Ty::Optional(_) => "use move to transfer an Option",
        Ty::RecoveryPair(..) => "use move to transfer the cleanup owner and error together",
        Ty::ResultPair(_) => "use move to transfer a pair of results",
        Ty::Result(..) => "use move to transfer a Result",
        Ty::ResultRef => "inspect a borrowed result with `match &name`",
        Ty::SelectedStorage(..) => "read the borrowed field with `.*.bytes()` or `.*.asStr()`",
        Ty::FieldRef | Ty::SelectedField(..) => "use `.*` to read a borrowed field",
        Ty::ByteRef(_) => "pass the reference directly or use `.*` to copy its byte",
        Ty::ByteArray => "cannot copy a byte array implicitly, use `copy` for independent storage",
        Ty::Buffer(s) if s.view == crate::data::View::Text => {
            "cannot copy a String, use move to transfer ownership"
        }
        Ty::RustOwner(_) => "cannot copy a Rust owner, use move to transfer ownership",
        Ty::Arena => "cannot copy an arena, pass it with `&mut`",
        Ty::Capability(..) => "pass the borrowed capability directly",
        Ty::AppendDir(_) => "cannot copy a directory grant",
        Ty::OwnedFile(_) | Ty::AppendFile(_) => {
            "cannot copy an append handle, pass it by mutable borrow"
        }
        Ty::Buffer(_) | Ty::Allocator(_) => "cannot copy a buffer or allocator",
        _ => return Ok(()),
    };
    Err(Error::new(span.clone(), message))
}

pub fn moved_owner(expr: &Expr) -> Result<&str> {
    match &expr.kind {
        Kind::Move(name) => Ok(name),
        _ => Err(Error::new(
            expr.span.clone(),
            "free requires an explicit move",
        )),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Step {
    dest: LocalId,
    source: Option<LocalId>,
    take: bool,
}

// Keep the instruction order. Even a definition without a source
// can make a previously moved slot available on a loop back edge.
pub(crate) fn steps(body: &Body, block: BlockId) -> impl Iterator<Item = Step> + '_ {
    body.blocks[block].instructions.iter().map(|inst| {
        let source = match inst.op {
            Op::Take(src)
            | Op::IsSome(src)
            | Op::IsMember(src, _)
            | Op::IsCase(src, _)
            | Op::FieldAddress(src, _)
            | Op::BorrowPlace(src)
            | Op::LendFields(src, _)
            | Op::StoreField(src, _, _)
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
            | Op::FieldView(src, _)
            | Op::Field(src, _) => Some(src),
            Op::CheckLive(src) if matches!(body.locals[src].0, Ty::Error(_) | Ty::Union(_)) => {
                Some(src)
            }
            Op::Copy(src)
                if matches!(
                    body.locals[src].0,
                    Ty::Record(_)
                        | Ty::Parameter(ParameterType::Copy(_))
                        | Ty::Union(_)
                        | Ty::Error(_)
                ) =>
            {
                Some(src)
            }
            _ => None,
        };
        Step {
            dest: inst.dest,
            source,
            take: matches!(inst.op, Op::Take(_)),
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Site {
    block: BlockId,
    instruction: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Conflict {
    local: LocalId,
    first: Site,
    later: Site,
}

impl Conflict {
    pub(crate) fn diagnostic(self, body: &Body) -> Error {
        let span = |site: Site| {
            let inst = &body.blocks[site.block].instructions[site.instruction];
            body.sites[inst.site].clone()
        };
        let reason = match body.locals[self.local].0 {
            Ty::OwnedFile(_) => "use of a closed or moved file",
            Ty::Record(_) | Ty::Parameter(ParameterType::Copy(_)) => "use of a moved struct",
            Ty::Union(_) => "use of a moved union",
            Ty::Error(_) if body.success_enums.contains(&self.local) => "use of a moved enum",
            Ty::Error(_) => "use of a moved error",
            Ty::Optional(_) => "use of a moved Option",
            _ => "use of a moved result",
        };
        Error::new(span(self.later), reason).related(span(self.first), "first moved here")
    }
}

// A binding is unavailable if any incoming path moved it.
pub(crate) fn analyze<I, S>(entry: BlockId, block: impl Fn(BlockId) -> (I, S)) -> Option<Conflict>
where
    I: Iterator<Item = Step>,
    S: Iterator<Item = BlockId>,
{
    use std::collections::BTreeMap;
    let mut incoming = BTreeMap::from([(entry, BTreeMap::<LocalId, Site>::new())]);
    let mut work = vec![entry];
    while let Some(id) = work.pop() {
        let (instructions, successors) = block(id);
        let mut moved = incoming[&id].clone();
        for (instruction, step) in instructions.enumerate() {
            moved.remove(&step.dest);
            let Some(local) = step.source else { continue };
            let site = Site {
                block: id,
                instruction,
            };
            if let Some(&first) = moved.get(&local) {
                return Some(Conflict {
                    local,
                    first,
                    later: site,
                });
            }
            if step.take {
                moved.insert(local, site);
            }
        }
        for next in successors {
            if let Some(old) = incoming.get_mut(&next) {
                let before = old.len();
                old.extend(moved.clone());
                if before == old.len() {
                    continue;
                }
            } else {
                incoming.insert(next, moved.clone());
            }
            work.push(next);
        }
    }
    None
}

pub fn check(body: &Body) -> Result<()> {
    // Only Take can add an entry to the moved set.
    if !body
        .blocks
        .values()
        .flat_map(|b| &b.instructions)
        .any(|i| matches!(i.op, Op::Take(_)))
    {
        return Ok(());
    }
    check_flow(body)
}

pub(crate) fn check_flow(body: &Body) -> Result<()> {
    let conflict = analyze(body.entry, |id| {
        (steps(body, id), body.blocks[id].exit.successors())
    });
    conflict.map_or(Ok(()), |problem| Err(problem.diagnostic(body)))
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn error_move_requires_ownership_for_each_constructor_and_exit() {
        let source = include_str!("../tests/programs/error-move.alu");
        let redirect = include_str!("../tests/programs/info-redirect.alu");
        for (code, reason) in [
            (
                source.replace("let saved = move e;", "let saved = e;"),
                "transfer the error with `move e`",
            ),
            (
                source.replace("move saved", "saved"),
                "transfer the error with `move saved`",
            ),
            (
                source.replace("move second", "second"),
                "transfer the error with `move second`",
            ),
            (
                source.replace("move saved", "copy saved"),
                "cannot copy an error",
            ),
            (
                redirect.replace("panic(move e)", "panic(e)"),
                "transfer the error with `move e`",
            ),
            (
                redirect.replace("Raise.raise(move p)", "Raise.raise(p)"),
                "transfer the error with `move p`",
            ),
        ] {
            let diagnostic = compile(&code).err().unwrap().message;
            assert!(diagnostic.contains(reason), "{diagnostic}");
        }
        for code in [
            source.replace(
                "let saved = move e;",
                "let saved = move e; discard e.incomplete();",
            ),
            source.replace(
                "if e.incomplete()",
                "if i == 1 { let gone = move e; } if e.incomplete()",
            ),
        ] {
            let diagnostic = compile(&code).err().unwrap().message;
            assert!(diagnostic.contains("use of a moved error"), "{diagnostic}");
        }
    }

    #[test]
    fn copy_argument_supports_returns_unions_and_handlers_but_excludes_owners() {
        let label = include_str!("../tests/programs/copy-argument.alu");
        let wrapped = format!(
            "fn duplicate(label: Label) -> Label from label {{ copy label }} {}",
            label.replace("= copy label;", "= duplicate(copy label);")
        );
        let union = include_str!("../tests/programs/scalar-union.alu")
            .replace("let other = copy token;", "")
            .replace("classify(move token)", "classify(copy token)")
            .replace("classify(move other)", "classify(move token)");
        let effect = include_str!("../tests/programs/line-number.alu")
            .replace("let saved = copy n;", "")
            .replace("report(move n);", "report(copy n);")
            .replace("saved.value", "n.value");
        for source in [wrapped, union, effect] {
            let program = compile(&source).unwrap();
            for argc in 1..=2 {
                let status = program.command(
                    &vec![b"arg".as_slice(); argc],
                    &mut std::io::empty(),
                    &mut vec![],
                    &mut vec![],
                    &mut crate::allocation::System,
                );
                assert_eq!(status, Some(0), "{source}");
            }
        }
        let owner = include_str!("../tests/programs/deferred-owner.alu").replace(
            "    defer Message.release(move message, alloc);",
            "    Message.release(copy message, alloc);",
        );
        let error = compile(&owner).err().unwrap();
        assert_eq!(&owner[error.span], "copy message");
        assert!(error.message.contains("does not implement Copy"));
    }

    #[test]
    fn aggregate_moves_require_explicit_copies_of_fixed_storage() {
        let src = include_str!("../tests/programs/copy-array.alu");
        for s in [
            src.to_owned(),
            src.replace("65536", "4")
                .replace("65535", "3")
                .replace("65534", "2"),
            "fn empty() -> usize { let a = [0u8; 0]; let b = copy a; b.len() }".to_owned(),
        ] {
            compile(&s).unwrap();
        }
        for (s, reason) in [
            (src.replace("copy header", "header"), "cannot copy"),
            (
                src.replace("saved[65534] =", "saved[65536] ="),
                "byte index",
            ),
            (
                include_str!("../tests/programs/copy-owner.alu").to_owned(),
                "cannot copy a buffer",
            ),
            (
                "fn f(a: &mut [u8]) -> Unit { let b = copy a; }".to_owned(),
                "exclusive reference",
            ),
        ] {
            let e = compile(&s).err().unwrap();
            assert!(e.message.contains(reason), "{e:?}");
        }
    }
}
