use crate::data::{Binary, BlockId, Body, Exit, Instruction, LocalId, Op, Ty};
use std::collections::HashMap;

#[derive(Clone, Default, PartialEq, Eq)]
struct Offset {
    lengths: Vec<LocalId>,
    bytes: usize,
}

#[derive(Default)]
struct Layout {
    offsets: HashMap<LocalId, Offset>,
    end: Offset,
    pattern: Vec<u8>,
}

impl Layout {
    fn stores(&mut self, array: LocalId, instructions: &[Instruction]) -> Option<()> {
        for inst in instructions {
            let value = match inst.op {
                Op::Constant(bytes) => Offset {
                    bytes,
                    lengths: vec![],
                },
                Op::Len(src) => Offset {
                    bytes: 0,
                    lengths: vec![src],
                },
                Op::Copy(x) => self.offsets.get(&x)?.clone(),
                Op::Binary(Binary::Add, x, y) => {
                    let mut sum = self.offsets.get(&x)?.clone();
                    let rhs = self.offsets.get(&y)?;
                    // Each of the two path components admits at most one wildcard.
                    if sum.lengths.len() + rhs.lengths.len() > 2 {
                        return None;
                    }
                    sum.lengths.extend(&rhs.lengths);
                    sum.bytes = sum.bytes.checked_add(rhs.bytes)?;
                    sum
                }
                Op::Store(dst, at, byte) if dst == array && self.offsets.get(&at)? == &self.end => {
                    let value = self.offsets.get(&byte)?;
                    let byte = u8::try_from(value.bytes).ok()?;
                    if !value.lengths.is_empty() || byte == b'*' {
                        return None;
                    }
                    self.pattern.push(byte);
                    self.end.bytes += 1;
                    continue;
                }
                _ => return None,
            };
            self.offsets.insert(inst.dest, value);
        }
        Some(())
    }

    fn copy_loop(
        &mut self,
        array: LocalId,
        head: &[Instruction],
        test: LocalId,
        body: &[Instruction],
    ) -> Option<()> {
        let [read, len, cmp] = head else { return None };
        let Op::Copy(counter) = read.op else {
            return None;
        };
        let Op::Len(src) = len.op else { return None };
        if cmp.dest != test
            || cmp.op != Op::Binary(Binary::Lt, read.dest, len.dest)
            || self.offsets.remove(&counter)? != Offset::default()
        {
            return None;
        }
        let [index, rest @ ..] = body else {
            return None;
        };
        if index.op != Op::Copy(counter) {
            return None;
        }
        let (at, rest) = if let [add, tail @ ..] = rest
            && let Op::Binary(Binary::Add, base, i) = add.op
            && i == index.dest
            && self.offsets.get(&base)? == &self.end
        {
            (add.dest, tail)
        } else if self.end == Offset::default() {
            (index.dest, rest)
        } else {
            return None;
        };
        let [i, byte, store, one, step] = rest else {
            return None;
        };
        if i.op != Op::Copy(counter)
            || byte.op != Op::Index(src, i.dest)
            || store.op != Op::Store(array, at, byte.dest)
            || one.op != Op::Constant(1)
            || step.op != Op::Binary(Binary::Add, counter, one.dest)
            || step.dest != counter
        {
            return None;
        }
        self.end.lengths.push(src);
        self.pattern.push(b'*');
        Some(())
    }
}

pub(super) fn components(
    body: &Body,
    block: BlockId,
    index: usize,
    path: LocalId,
    rule: &[u8],
) -> Option<Vec<LocalId>> {
    let (view, tail) = body.blocks[block].instructions[..index].split_last()?;
    let Op::Slice(array, start, end) = view.op else {
        return None;
    };
    // A star stands for one legal, nonempty component. Using the star
    // itself as a witness also checks the fixed bytes and wildcard count.
    if view.dest != path
        || body.locals[array].0 != Ty::ByteArray
        || !rule.contains(&b'*')
        || !crate::adr_0029_scoped_io::append::matches(rule, rule)
    {
        return None;
    }

    // Walk back one complete loop per wildcard. No other edge can enter
    // the loop or reach the following stores without finishing the copy.
    let predecessors = |target| {
        body.blocks
            .iter()
            .filter_map(|(id, b)| b.exit.successors().any(|next| next == target).then_some(id))
            .collect::<Vec<_>>()
    };
    let mut loops = vec![];
    let mut next = block;
    for _ in rule.iter().filter(|&&b| b == b'*') {
        let [head] = predecessors(next)[..] else {
            return None;
        };
        let Exit::Branch { test, yes, no } = body.blocks[head].exit else {
            return None;
        };
        if no != next
            || body.blocks[yes].exit != Exit::Jump(head)
            || predecessors(yes) != [head]
            || [next, head, yes].contains(&body.entry)
        {
            return None;
        }
        let mut incoming = predecessors(head);
        incoming.retain(|&id| id != yes);
        let [before] = incoming[..] else { return None };
        if body.blocks[before].exit != Exit::Jump(head) {
            return None;
        }
        loops.push((before, head, test, yes));
        next = before;
    }
    let mut layout = Layout::default();
    for (before, head, test, yes) in loops.into_iter().rev() {
        layout.stores(array, &body.blocks[before].instructions)?;
        layout.copy_loop(
            array,
            &body.blocks[head].instructions,
            test,
            &body.blocks[yes].instructions,
        )?;
    }
    layout.stores(array, tail)?;
    (layout.offsets.get(&start)? == &Offset::default()
        && layout.offsets.get(&end)? == &layout.end
        && layout.pattern == rule
        && layout
            .end
            .lengths
            .iter()
            .all(|&src| body.locals[src].0 == Ty::Bytes))
    .then_some(layout.end.lengths)
}
