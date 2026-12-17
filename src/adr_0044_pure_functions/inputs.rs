//! Keep a numeric input or view length only if every path agrees.
//! Wait for loop back edges before spending the interpreter's step budget.
use crate::data::*;
use la_arena::ArenaMap;
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct Known(BTreeMap<LocalId, usize>);

impl Known {
    pub fn read(&self, id: &LocalId) -> Option<usize> {
        self.0.get(id).copied()
    }

    pub fn assign(&mut self, id: LocalId, value: Option<usize>) {
        if let Some(n) = value {
            self.0.insert(id, n);
        } else {
            self.0.remove(&id);
        }
    }

    pub fn step(&mut self, inst: &Instruction) {
        let value = match &inst.op {
            Op::BoundLiteral(n) | Op::Constant(n) | Op::Array(_, n) => Some(*n),
            Op::Bytes(bytes) => Some(bytes.len()),
            Op::SnapshotLimit(x) | Op::Len(x) | Op::Copy(x) => self.read(x),
            Op::Binary(Binary::Add, a, b) => self
                .read(a)
                .zip(self.read(b))
                .and_then(|(a, b)| a.checked_add(b)),
            Op::Binary(Binary::Sub, a, b) => self
                .read(a)
                .zip(self.read(b))
                .and_then(|(a, b)| a.checked_sub(b)),
            Op::Binary(Binary::Mul, a, b) => self
                .read(a)
                .zip(self.read(b))
                .and_then(|(a, b)| a.checked_mul(b)),
            Op::Binary(Binary::Div, a, b) => self
                .read(a)
                .zip(self.read(b))
                .and_then(|(a, b)| a.checked_div(b)),
            Op::Binary(Binary::Rem, a, b) => self
                .read(a)
                .zip(self.read(b))
                .and_then(|(a, b)| a.checked_rem(b)),
            // Unknown writes, including ForgetCounter after a handler,
            // replace any earlier constant at the destination.
            _ => None,
        };
        self.assign(inst.dest, value);
    }
}

pub fn incoming(body: &Body) -> ArenaMap<BlockId, Known> {
    let mut entries = ArenaMap::new();
    if !body
        .blocks
        .values()
        .flat_map(|b| &b.instructions)
        .any(|i| matches!(i.op, Op::BoundCall(..)))
    {
        return entries;
    }
    let mut pending = vec![body.entry];
    entries.insert(body.entry, Known::default());
    while let Some(block) = pending.pop() {
        let mut out = entries[block].clone();
        let code = &body.blocks[block];
        for inst in &code.instructions {
            out.step(inst);
        }
        if let Exit::Propagate { dest, .. } = code.exit {
            out.assign(dest, None);
        }
        for next in code.exit.successors() {
            if let Some(previous) = entries.get_mut(next) {
                let before = previous.0.len();
                previous.0.retain(|id, value| out.read(id) == Some(*value));
                if before == previous.0.len() {
                    continue;
                }
            } else {
                entries.insert(next, out.clone());
            }
            pending.push(next);
        }
    }
    entries
}
