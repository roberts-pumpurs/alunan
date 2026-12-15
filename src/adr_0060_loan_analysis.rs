use crate::{
    data::*,
    diagnostic::{Error, Result},
};
use std::collections::BTreeMap;

// Each view may point into several owners after a join. An invalidating
// access matters only if a later use can still reach that loan.
#[derive(Clone)]
struct Loan {
    origin: Span,
    conflict: Option<Span>,
}
type Loans = BTreeMap<(LocalId, LocalId), Loan>;

fn merge(into: &mut Loans, from: &Loans) -> bool {
    let mut changed = false;
    for (&key, loan) in from {
        if into
            .get(&key)
            .is_none_or(|old| old.conflict.is_none() && loan.conflict.is_some())
        {
            into.insert(key, loan.clone());
            changed = true;
        }
    }
    changed
}

fn transfer(loans: &mut Loans, inst: &Instruction, body: &Body, from: &[usize]) -> Result<()> {
    let ty = body.locals[inst.dest].0;
    let exclusive = |id: LocalId| matches!(body.locals[id].0, Ty::Buffer(_) | Ty::ByteArray);
    let mut new = Loans::new();
    if let Op::Slice(owner, ..) | Op::BufferView(owner) = inst.op {
        new.insert(
            (inst.dest, owner),
            Loan {
                origin: inst.span.clone(),
                conflict: None,
            },
        );
    }
    if let Op::Call(_, args, _) = &inst.op {
        for &index in from {
            let owner = args[index];
            if exclusive(owner) {
                new.insert(
                    (inst.dest, owner),
                    Loan {
                        origin: inst.span.clone(),
                        conflict: None,
                    },
                );
            }
        }
    }
    for (&(view, owner), loan) in loans.iter_mut() {
        let (reads, writes) = match &inst.op {
            Op::Call(_, args, _) => (
                args.contains(&view),
                exclusive(owner) && args.contains(&owner),
            ),
            Op::Append { buffer, bytes, .. } => (*bytes == view, *buffer == owner),
            Op::Copy(id)
            | Op::Len(id)
            | Op::Index(id, _)
            | Op::Write(id)
            | Op::CheckPredicate(id, _) => (*id == view, false),
            Op::Clear(id)
            | Op::Free { buffer: id, .. }
            | Op::Store(id, ..)
            | Op::Read(id)
            | Op::CheckLive(id) => (false, *id == owner),
            _ => (false, false),
        };
        if writes && loan.conflict.is_none() {
            loan.conflict = Some(inst.span.clone());
        }
        if reads {
            if let Some(conflict) = &loan.conflict {
                return Err(Error::new(
                    conflict.clone(),
                    "exclusive access would invalidate borrowed bytes",
                )
                .related(loan.origin.clone(), "borrow starts here")
                .related(inst.span.clone(), "this use still needs the bytes"));
            }
            let inherited = match &inst.op {
                Op::Call(_, args, _) => from.iter().any(|&i| args[i] == view),
                _ => matches!(ty, Ty::Bytes | Ty::Arguments),
            };
            if inherited {
                new.insert((inst.dest, owner), loan.clone());
            }
        }
    }
    loans.retain(|(view, _), _| *view != inst.dest);
    loans.extend(new);
    Ok(())
}

pub fn check(
    body: &Body,
    sig: &Signature,
    functions: &[Signature],
    defs: &crate::effects::Definitions,
) -> Result<()> {
    let params = body
        .locals
        .iter()
        .skip(sig.captures.len())
        .take(sig.params.len())
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    let mut initial = Loans::new();
    for &id in &params {
        if matches!(body.locals[id].0, Ty::Bytes | Ty::Arguments) {
            initial.insert(
                (id, id),
                Loan {
                    origin: sig.span.clone(),
                    conflict: None,
                },
            );
        }
    }
    let mut incoming = BTreeMap::from([(body.entry, initial)]);
    let mut work = vec![body.entry];
    while let Some(id) = work.pop() {
        let mut loans = incoming[&id].clone();
        let block = &body.blocks[id];
        for inst in &block.instructions {
            let from: &[usize] = match &inst.op {
                Op::Call(Target::Function(call), ..) => &functions[call.function].from,
                Op::Call(Target::Operation { service, slot, .. }, ..) => {
                    &defs.services[*service].operations[*slot].from
                }
                _ => &[],
            };
            transfer(&mut loans, inst, body, from)?;
        }
        if let Exit::Return(Some(value)) = block.exit
            && let Some((_, loan)) = loans.iter().find(|((view, owner), loan)| {
                *view == value
                    && (loan.conflict.is_some() || !sig.from.iter().any(|&i| params[i] == *owner))
            })
        {
            return Err(Error::new(
                block.span.clone(),
                "borrowed bytes could escape their owner",
            )
            .related(loan.origin.clone(), "borrow starts here"));
        }
        for next in block.exit.successors() {
            if let Some(old) = incoming.get_mut(&next) {
                if !merge(old, &loans) {
                    continue;
                }
            } else {
                incoming.insert(next, loans.clone());
            }
            work.push(next);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    use std::io;

    const SOURCE: &str = include_str!("../tests/programs/loan.alu");

    #[test]
    fn view_last_use_follows_both_arms_of_a_join() {
        let program = compile(SOURCE).unwrap();
        for (pattern, expected) in [(&b""[..], &b"xx\n"[..]), (b"abc", b"abc\n")] {
            let mut out = vec![];
            assert_eq!(
                program.stream(pattern, &mut io::empty(), &mut out),
                Some(Ok(true))
            );
            assert_eq!(out, expected);
        }
        for conflict in ["buffer.clear();", "array[0] = b'z';"] {
            let bad = SOURCE.replace(
                "Stdout.line(alias)?;",
                &format!("{conflict} Stdout.line(alias)?;"),
            );
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains("borrowed bytes"), "{error:?}");
        }
        let source = include_str!("../tests/programs/early-clear.alu");
        let error = compile(source).err().unwrap().render("bad.alu", source);
        for span in ["b.clear()", "b.bytes()", "Stdout.line(alias)"] {
            assert!(error.contains(span), "{error}");
        }
    }

    #[test]
    fn view_last_use_cannot_escape_or_cross_an_exclusive_call() {
        for s in [
            "fn bad() -> Bytes { let a = [0u8; 1]; &a[0..1] }",
            "fn bad() -> Bytes { let a = [0u8; 1]; let v = &a[0..1]; id(v) } fn id(x: Bytes) -> Bytes { x }",
            "fn bad() -> Unit { let mut a = [0u8; 1]; let v = &a[0..1]; both(v, &mut a); } fn both(v: Bytes, a: &mut [u8]) -> Unit {}",
            "fn bad() -> Unit { let mut a = [0u8; 1]; let v = &a[0..1]; let mut i = 0; while i < 2 { discard v.len(); a[0] = 0u8; i += 1; } }",
        ] {
            let err = compile(s).err().unwrap();
            assert!(err.message.contains("borrowed bytes"), "{err:?}");
        }
    }
}
