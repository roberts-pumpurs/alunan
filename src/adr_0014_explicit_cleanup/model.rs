//! Two blocks, two bindings and two shared views. Block liveness and
//! the owner slots are independent so the invariant can detect a leak
//! or duplicate owner. A view records its owner, block and the version of the bytes it saw.
use crate::{
    compiler::{Program, compile, lower_source},
    data::{Body, Exit, LineOutput, LocalId, Op, Ty},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Borrow { owner: usize, slot: usize },
    LastUse(usize),
    Clear(usize),
    Grow(usize),
    Move,
    Swap,
    Free(usize),
    Return,
}
use Step::*;

const SINGLE_VIEW: [Step; 7] = [
    Borrow { owner: 0, slot: 0 },
    Borrow { owner: 1, slot: 0 },
    LastUse(0),
    Move,
    Free(0),
    Free(1),
    Return,
];

#[derive(Clone, Copy, Debug)]
struct State {
    live: [bool; 2],
    owners: [Option<usize>; 2],
    version: [bool; 2],
    views: [Option<(usize, usize, bool)>; 2],
    returned: bool,
}

const ENTRY: State = State {
    live: [true, false],
    owners: [Some(0), None],
    version: [false; 2],
    views: [None; 2],
    returned: false,
};
const PAIR: State = State {
    live: [true; 2],
    owners: [Some(0), Some(1)],
    ..ENTRY
};

impl State {
    fn valid(self) -> bool {
        self.live.iter().enumerate().all(|(block, &live)| {
            self.owners.iter().filter(|&&b| b == Some(block)).count() == usize::from(live)
        }) && self.views.iter().flatten().all(|&(i, block, version)| {
            self.owners[i] == Some(block) && self.version[block] == version
        }) && !(self.returned && self.live.contains(&true))
    }

    fn permits(self, step: Step) -> bool {
        let exclusive = |i: usize| {
            self.owners[i].is_some() && self.views.iter().flatten().all(|&(owner, _, _)| owner != i)
        };
        !self.returned
            && match step {
                Borrow { owner, slot } => {
                    self.owners[owner].is_some() && self.views[slot].is_none()
                }
                LastUse(slot) => self.views[slot].is_some(),
                Move => exclusive(0) && self.owners[1].is_none(),
                Swap => exclusive(0) && exclusive(1),
                Clear(i) | Grow(i) | Free(i) => exclusive(i),
                Return => self.owners == [None; 2],
            }
    }

    fn apply(mut self, step: Step) -> Self {
        match step {
            Borrow { owner, slot } => {
                let block = self.owners[owner].unwrap();
                self.views[slot] = Some((owner, block, self.version[block]));
            }
            LastUse(slot) => self.views[slot] = None,
            // A successful replacement changes the bytes in the same logical
            // block. On allocation failure the caller keeps the entire state.
            Clear(i) | Grow(i) => self.version[self.owners[i].unwrap()] ^= true,
            Move => self.owners[1] = self.owners[0].take(),
            Swap => self.owners.swap(0, 1),
            Free(i) => self.live[self.owners[i].take().unwrap()] = false,
            Return => self.returned = true,
        }
        self
    }
}

fn check_steps(state: State) {
    if !state.valid() {
        return;
    }
    for step in SINGLE_VIEW.into_iter().chain([
        Borrow { owner: 0, slot: 1 },
        Borrow { owner: 1, slot: 1 },
        LastUse(1),
        Clear(0),
        Clear(1),
        Grow(0),
        Grow(1),
        Swap,
    ]) {
        if state.permits(step) {
            assert!(state.apply(step).valid(), "{state:?} {step:?}");
        }
    }
}

#[test]
fn ownership_model_each_permitted_step_preserves_unique_ownership_and_live_views() {
    assert!(ENTRY.valid());
    assert!(PAIR.valid());
    let bits = [[false, false], [true, false], [false, true], [true, true]];
    let mut views = vec![None];
    for owner in 0..2 {
        for block in 0..2 {
            for version in [false, true] {
                views.push(Some((owner, block, version)));
            }
        }
    }
    let slots = [None, Some(0), Some(1)];
    for live in bits {
        for owners in slots.into_iter().flat_map(|a| slots.map(|b| [a, b])) {
            for version in bits {
                for &first in &views {
                    for &second in &views {
                        for returned in [false, true] {
                            check_steps(State {
                                live,
                                owners,
                                version,
                                views: [first, second],
                                returned,
                            });
                        }
                    }
                }
            }
        }
    }
    let viewed = PAIR.apply(Borrow { owner: 1, slot: 0 });
    assert!(viewed.permits(Clear(0)));
    assert!(!viewed.permits(Swap));
    assert!(!viewed.apply(Swap).valid());
    // A check of only the first slot would permit all four invalidations.
    let state = ENTRY
        .apply(Borrow { owner: 0, slot: 0 })
        .apply(Borrow { owner: 0, slot: 1 })
        .apply(LastUse(0));
    assert!(state.valid());
    for step in [Clear(0), Grow(0), Move, Free(0)] {
        assert!(!state.permits(step));
        assert!(!state.apply(step).valid());
        assert!(state.apply(LastUse(1)).permits(step));
    }
}

// Follow the selected arm through the join. The only possible guard
// is the third parameter. A conditional result moves a temporary into
// a common slot in each arm, so both instructions implement one move.
fn steps(body: &Body, mut flag: Option<bool>, entry: State) -> Vec<Step> {
    let mut block = body.entry;
    let mut bindings: Vec<_> = body
        .locals
        .iter()
        .take(entry.owners.iter().flatten().count())
        .map(|(id, _)| id)
        .collect();
    let check_allocator = |buffer: LocalId, allocator: LocalId| {
        let storage = body.locals[buffer].0.storage().unwrap();
        assert_eq!(body.locals[allocator].0, Ty::Allocator(storage.brand));
    };
    let mut views = Vec::new();
    let mut steps = vec![];
    for _ in 0..body.blocks.len() {
        let code = &body.blocks[block];
        for inst in &code.instructions {
            let binding = |id| bindings.iter().position(|&b| b == id).unwrap();
            steps.push(match inst.op {
                Op::BufferView(owner) => {
                    let slot = views.len();
                    views.push(inst.dest);
                    Borrow {
                        owner: binding(owner),
                        slot,
                    }
                }
                Op::Copy(id) => {
                    // Carry the selected view into the common result at the join.
                    let slot = views.iter().position(|&v| v == id).unwrap();
                    views[slot] = inst.dest;
                    continue;
                }
                Op::Len(id) | Op::Write(LineOutput::Stdout, id) => {
                    LastUse(views.iter().position(|&v| v == id).unwrap())
                }
                Op::ReserveRelease(_) | Op::Bytes(_) => continue,
                Op::Append {
                    buffer,
                    allocator: Some(allocator),
                    ..
                } if buffer.field.is_none() => {
                    check_allocator(buffer.local, allocator);
                    Grow(binding(buffer.local))
                }
                Op::Swap([a, b]) if a.field.is_none() && b.field.is_none() => {
                    assert_eq!([binding(a.local), binding(b.local)], [0, 1]);
                    Swap
                }
                Op::Clear(place) if place.field.is_none() => Clear(binding(place.local)),
                Op::MoveBuffer(owner) if binding(owner) == 1 => {
                    assert_eq!(steps.last(), Some(&Move));
                    bindings[1] = inst.dest;
                    continue;
                }
                Op::MoveBuffer(owner) => {
                    assert_eq!(binding(owner), 0);
                    bindings.push(inst.dest);
                    Move
                }
                Op::Free { buffer, allocator } => {
                    check_allocator(buffer, allocator);
                    Free(binding(buffer))
                }
                Op::Constant(0) if code.exit == Exit::Return(Some(inst.dest)) => continue,
                _ => panic!("unexpected instruction at {:?}", body.sites[inst.site]),
            });
        }
        block = match code.exit {
            Exit::Branch { test, yes, no } => {
                assert_eq!(test, body.locals.iter().nth(2).unwrap().0);
                if flag.take().unwrap() { yes } else { no }
            }
            Exit::Jump(next) => next,
            Exit::Return(_) => {
                assert!(flag.is_none());
                steps.push(Return);
                return steps;
            }
            _ => panic!("unexpected exit"),
        };
    }
    panic!("cycle in a loop-free probe")
}

fn check(
    entry: State,
    source: &str,
    paths: &[(Option<bool>, Vec<Step>)],
) -> crate::diagnostic::Result<Program> {
    let graph = lower_source(source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
    for (flag, expected) in paths {
        assert_eq!(
            &steps(&graph.functions[0].body, *flag, entry),
            expected,
            "{source}"
        );
    }
    let legal = paths.iter().all(|(_, path)| {
        let mut state = entry;
        path.iter().all(|&step| {
            if !state.permits(step) {
                return false;
            }
            state = state.apply(step);
            true
        })
    });
    let result = compile(source);
    match &result {
        Ok(program) => {
            assert!(legal, "accepted {source}");
            for (flag, expected) in paths {
                assert_eq!(
                    &steps(&program.bodies[0], *flag, entry),
                    expected,
                    "{source}"
                );
            }
        }
        Err(err) => {
            assert!(
                !legal
                    && [
                        "moved buffer",
                        "without Buffer.free",
                        "invalidate borrowed bytes",
                        "buffer ownership differs across paths"
                    ]
                    .iter()
                    .any(|reason| err.message.contains(reason)),
                "{source}\n{err:?}"
            );
        }
    }
    result
}

fn statements(path: &[Step]) -> String {
    path.iter()
        .map(|step| match step {
            Borrow { owner: 0, slot: 0 } => "let v = a.bytes();\n",
            Borrow { owner: 1, slot: 0 } => "let v = b.bytes();\n",
            Borrow { owner: 0, slot: 1 } => "let w = a.bytes();\n",
            Borrow { owner: 1, slot: 1 } => "let w = b.bytes();\n",
            LastUse(0) => "discard v.len();\n",
            LastUse(1) => "discard w.len();\n",
            Clear(0) => "a.clear();\n",
            Clear(1) => "b.clear();\n",
            Swap => "Buffer.swap(&mut a, &mut b);\n",
            Move => "let mut b = move a;\n",
            Free(0) => "Buffer.free(move a, alloc);\n",
            Free(1) => "Buffer.free(move b, alloc);\n",
            Return => "return ();\n",
            _ => unreachable!(),
        })
        .collect()
}

#[test]
fn ownership_model_straight_line_programs_match_before_and_after_erasure() {
    let mut counts = [0; 2];
    let mut pending = vec![Vec::new()];
    while let Some(path) = pending.pop() {
        let moved = path.contains(&Move);
        let borrowed = path.contains(&Borrow { owner: 0, slot: 0 })
            || path.contains(&Borrow { owner: 1, slot: 0 });
        let unread = borrowed && !path.contains(&LastUse(0));
        let frees = path.iter().filter(|s| matches!(s, Free(_))).count();
        for step in SINGLE_VIEW {
            // Enforce only declaration order and the size of the fragment.
            // Let the model decide whether any binding is still usable.
            let include = match step {
                Borrow { owner: i, slot: 0 } => !borrowed && (i == 0 || moved),
                LastUse(0) => unread,
                Swap | Clear(_) | Grow(_) | LastUse(_) | Borrow { .. } => unreachable!(),
                Move => !moved,
                Free(i) => frees < 2 && (i == 0 || moved),
                Return => false,
            };
            if include {
                let mut next = path.clone();
                next.push(step);
                pending.push(next);
            }
        }
        if unread {
            continue;
        }
        let source = format!(
            "fn check<A>(a: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {{\n{}}}",
            statements(&path)
        );
        let mut expected = path;
        expected.push(Return);
        counts[usize::from(check(ENTRY, &source, &[(None, expected)]).is_ok())] += 1;
    }
    assert_eq!(counts, [149, 5]);
}

#[test]
fn ownership_model_joins_keep_only_the_binding_owned_on_each_reaching_path() {
    const HEADER: &str =
        "fn check<A>(a: Buffer<A>, alloc: &mut Allocator<A>, flag: Bool) -> Unit needs Free<A>";
    let arms: &[&[Step]] = &[
        &[],
        &[Move],
        &[Free(0)],
        &[Move, Free(1)],
        &[Move, Free(1), Return],
    ];
    let mut counts = [0; 2];
    for &yes in arms {
        for &no in arms {
            if yes.ends_with(&[Return]) && no.ends_with(&[Return]) {
                continue;
            }
            for tail in [
                &[][..],
                &[Free(0)],
                &[Borrow { owner: 0, slot: 0 }, LastUse(0), Free(0)],
            ] {
                let source = format!(
                    "{HEADER} {{\nif flag {{ {} }} else {{ {} }}\n{} }}",
                    statements(yes),
                    statements(no),
                    statements(tail)
                );
                let paths = [(true, yes), (false, no)].map(|(flag, arm)| {
                    let mut path = arm.to_vec();
                    if !path.ends_with(&[Return]) {
                        path.extend_from_slice(tail);
                        path.push(Return);
                    }
                    (Some(flag), path)
                });
                counts[usize::from(check(ENTRY, &source, &paths).is_ok())] += 1;
            }
        }
    }
    for i in [0, 1] {
        let tail = [Borrow { owner: i, slot: 0 }, LastUse(0), Free(i)];
        let source = format!(
            "{HEADER} {{ let b = if flag {{ move a }} else {{ move a }}; {} }}",
            statements(&tail)
        );
        let paths = [true, false].map(|flag| {
            (
                Some(flag),
                vec![
                    Move,
                    Borrow { owner: i, slot: 0 },
                    LastUse(0),
                    Free(i),
                    Return,
                ],
            )
        });
        counts[usize::from(check(ENTRY, &source, &paths).is_ok())] += 1;
    }
    assert_eq!(counts, [59, 15]);
}

#[test]
fn ownership_model_two_views_end_independently_on_either_owner() {
    let mut counts = [0; 2];
    for owner in [0, 1] {
        let v = Borrow { owner, slot: 0 };
        let w = Borrow { owner, slot: 1 };
        for reads in [
            [v, LastUse(0), w, LastUse(1)],
            [v, w, LastUse(0), LastUse(1)],
            [v, w, LastUse(1), LastUse(0)],
        ] {
            for pos in 0..=reads.len() {
                for step in [Clear(owner), Free(owner), Move] {
                    if step == Move && owner == 1 {
                        continue;
                    }
                    // Both views must be declared before consuming their owner.
                    if matches!(step, Free(_) | Move) && !reads[..pos].contains(&w) {
                        continue;
                    }
                    let mut path = Vec::new();
                    if owner == 1 {
                        path.push(Move);
                    }
                    path.extend_from_slice(&reads[..pos]);
                    path.push(step);
                    path.extend_from_slice(&reads[pos..]);
                    match step {
                        Move => path.push(Free(1)),
                        Clear(_) => path.push(Free(owner)),
                        _ => {}
                    }
                    let source = format!(
                        "fn check<A>(mut a: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {{\n{}}}",
                        statements(&path)
                    );
                    path.push(Return);
                    counts[usize::from(check(ENTRY, &source, &[(None, path)]).is_ok())] += 1;
                }
            }
        }
    }
    assert_eq!(counts, [31, 23]);
}

#[test]
fn ownership_model_swaps_require_both_loans_to_end() {
    let mut counts = [0; 2];
    for first in 0..2 {
        for second in 0..2 {
            for last in 0..2 {
                let reads = [
                    Borrow {
                        owner: first,
                        slot: 0,
                    },
                    Borrow {
                        owner: second,
                        slot: 1,
                    },
                    LastUse(1 - last),
                    LastUse(last),
                ];
                for pos in 0..=reads.len() {
                    for step in [Swap, Clear(0), Clear(1), Free(0), Free(1)] {
                        let mut path = reads[..pos].to_vec();
                        path.push(step);
                        path.extend_from_slice(&reads[pos..]);
                        for release in [Free(0), Free(1)] {
                            if step != release {
                                path.push(release);
                            }
                        }
                        let source = format!(
                            "fn check<A>(mut a: Buffer<A>, mut b: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {{\n{}}}",
                            statements(&path)
                        );
                        path.push(Return);
                        counts[usize::from(check(PAIR, &source, &[(None, path)]).is_ok())] += 1;
                    }
                }
            }
        }
    }
    assert_eq!(counts, [96, 104]);
}

#[test]
fn ownership_model_loop_renews_both_views_after_each_swap() {
    let source = include_str!("../../tests/programs/swap-loop.alu");
    let program = compile(source).unwrap();
    let mut state = PAIR;
    let mut expected = Vec::new();
    for count in 0..=3 {
        let mut out = vec![];
        let status = program.command(
            &[b"x".as_slice(); 4][..=count],
            &mut std::io::empty(),
            &mut out,
            &mut vec![],
            &mut crate::allocation::System,
        );
        assert_eq!(status, Some(0));
        assert_eq!(out, expected);
        for slot in 0..2 {
            let borrow = Borrow { owner: slot, slot };
            assert!(state.permits(borrow));
            state = state.apply(borrow);
        }
        for slot in 0..2 {
            assert!(!state.permits(Swap));
            let (_, block, _) = state.views[slot].unwrap();
            expected.extend([b"ab"[block], b'\n']);
            state = state.apply(LastUse(slot));
        }
        assert!(state.permits(Swap));
        state = state.apply(Swap);
        assert!(state.valid());
    }
    assert_eq!(state.owners, PAIR.owners);

    for view in ["v", "w"] {
        let read = format!("discard Stdout.line({view});");
        let stale = source
            .replace(&read, "")
            .replace("i +=", &format!("{read} i +="));
        let error = compile(&stale).err().expect("view survived swap");
        assert!(
            error.message.contains("invalidate borrowed bytes"),
            "{error:?}"
        );
        assert!(
            error
                .labels()
                .iter()
                .any(|(span, label)| label == "this use still needs the bytes"
                    && read.contains(&stale[span.clone()])),
            "{error:?}"
        );
    }
}

#[path = "../../tests/support/arena_join.rs"]
mod arena_join;

#[test]
fn ownership_model_growth_preserves_the_other_view_at_the_join() {
    let paths = |[first, second]: [usize; 2]| {
        [0, 1].map(|owner| {
            (
                Some(owner == 0),
                vec![
                    Borrow {
                        owner: 1 - owner,
                        slot: 0,
                    },
                    Grow(owner),
                    Borrow { owner, slot: 1 },
                    LastUse(1),
                    LastUse(0),
                    Free(first),
                    Free(second),
                    Return,
                ],
            )
        })
    };
    for case in arena_join::programs() {
        let arms = paths(case.cleanup);
        let program = check(PAIR, &case.source, &arms).unwrap();
        for (target, (_, path)) in arms.iter().enumerate() {
            let expected = case.run(target);
            let mut state = PAIR;
            let mut releases = String::new();
            for &step in path {
                assert!(state.permits(step));
                if step == Grow(case.full) {
                    continue;
                }
                if let Grow(owner) | Free(owner) = step {
                    let block = state.owners[owner].unwrap();
                    releases.push(if state.version[block] {
                        '3'
                    } else {
                        ['1', '2'][block]
                    });
                }
                state = state.apply(step);
            }
            assert_eq!(expected.releases, releases);
            let mut out = vec![];
            let status = program.command(
                &[b"test".as_slice(), b"left"][..=usize::from(target == 0)],
                &mut std::io::empty(),
                &mut out,
                &mut vec![],
                &mut crate::allocation::System,
            );
            assert_eq!(status, Some(0));
            assert_eq!(
                out,
                expected.output.as_bytes(),
                "target={target}\n{}",
                case.source
            );
        }
    }

    let paths = paths([1, 0]);
    for (owner, (view, buffer, pool, wrong)) in
        [("v", "a", "left", "right"), ("w", "b", "right", "left")]
            .into_iter()
            .enumerate()
    {
        let other = ["b", "a"][owner];
        let stale = arena_join::SOURCE.replace(
            &format!("let {view} = {other}.bytes()"),
            &format!("let {view} = {buffer}.bytes()"),
        );
        let mut conflict = paths.clone();
        conflict[owner].1[0] = Borrow { owner, slot: 0 };
        let error = check(PAIR, &stale, &conflict).err().unwrap();
        assert!(error.message.contains("invalidate borrowed bytes"));
        assert_eq!(
            &stale[error.span],
            format!("appendGrowing(&mut {buffer}, b\"+\", {pool})")
        );

        let missing =
            arena_join::SOURCE.replace(&format!("defer Buffer.free(move {buffer}, {pool});"), "");
        let mut leak = paths.clone();
        for (_, path) in &mut leak {
            path.retain(|step| *step != Free(owner));
        }
        let error = check(PAIR, &missing, &leak).err().unwrap();
        assert!(error.message.contains("without Buffer.free"));

        let call = "grow(move a, move b, argv.len() > 1, left, right);";
        for use_after_move in [
            format!("{buffer}.bytes()"),
            format!("appendGrowing(&mut {buffer}, b\"+\", {pool})"),
        ] {
            let moved =
                arena_join::SOURCE.replace(call, &format!("{call} discard {use_after_move};"));
            let error = compile(&moved).err().expect("used a moved buffer");
            assert!(error.message.contains("moved buffer"), "{error:?}");
            assert_eq!(&moved[error.span], use_after_move);
        }

        for arg in [format!("move {buffer}"), format!("&mut {buffer}, b\"+\"")] {
            let bad =
                arena_join::SOURCE.replace(&format!("{arg}, {pool}"), &format!("{arg}, {wrong}"));
            let error = compile(&bad).err().expect("accepted the wrong allocator");
            assert!(
                error.message.contains("allocator identity mismatch"),
                "{error:?}"
            );
            assert_eq!(&bad[error.span], wrong);
        }
    }
}

#[test]
fn ownership_model_growth_reuses_a_slot_without_reviving_the_old_view() {
    use crate::{
        allocation::{Allocator, System},
        stream::Failure,
    };
    use std::fmt::Write;

    struct Host {
        succeeds: [bool; 2],
        requests: usize,
        slots: [Option<(usize, *const u8)>; 3],
        trace: String,
    }

    impl Allocator for Host {
        fn allocate(&mut self, size: usize) -> Result<Vec<u8>, Failure> {
            self.requests += 1;
            let id = self.requests;
            if id > 2 && !self.succeeds[id - 3] {
                writeln!(self.trace, "fail {id} {size}").unwrap();
                return Err(Failure::OutOfMemory);
            }
            let block = System.allocate(size)?;
            let slot = self.slots.iter().position(Option::is_none).unwrap();
            self.slots[slot] = Some((id, block.as_ptr()));
            writeln!(self.trace, "alloc {id} {size} {slot}").unwrap();
            Ok(block)
        }

        fn free(&mut self, block: Vec<u8>) {
            let slot = self
                .slots
                .iter()
                .position(|s| s.is_some_and(|(_, p)| p == block.as_ptr()))
                .unwrap();
            let (id, _) = self.slots[slot].take().unwrap();
            writeln!(self.trace, "free {id} {slot}").unwrap();
        }
    }

    for (source, cleanup) in arena_join::repeated_programs() {
        let [first, second] = cleanup;
        let path = vec![
            Borrow { owner: 1, slot: 0 },
            Grow(0),
            Grow(0),
            Borrow { owner: 0, slot: 1 },
            LastUse(1),
            LastUse(0),
            Free(first),
            Free(second),
            Return,
        ];
        let program = check(PAIR, &source, &[(None, path.clone())]).unwrap();
        for succeeds in arena_join::OUTCOMES {
            let expected = arena_join::repeated(cleanup, succeeds);
            let mut host = Host {
                succeeds,
                requests: 0,
                slots: [None; 3],
                trace: String::new(),
            };
            let mut output = vec![];
            let status = program.command(
                &[b"test"],
                &mut std::io::empty(),
                &mut output,
                &mut vec![],
                &mut host,
            );
            assert_eq!(host.trace, expected.trace);
            assert_eq!(output, expected.output.as_bytes());
            assert_eq!(status, Some(0));
        }

        for (index, suffix) in ["+", "!"].into_iter().enumerate() {
            let append = format!(r#"appendGrowing(&mut a, b"{suffix}", alloc)"#);
            let stale = source.replace("let saved = b.bytes();", "").replace(
                &format!("discard {append}"),
                &format!("let saved = a.bytes(); discard {append}"),
            );
            let mut conflict = path.clone();
            conflict.remove(0);
            conflict.insert(index, Borrow { owner: 0, slot: 0 });
            let err = check(PAIR, &stale, &[(None, conflict)]).err().unwrap();
            assert!(err.message.contains("invalidate borrowed bytes"));
            assert_eq!(&stale[err.span.clone()], append);
            for (label, site) in [
                ("borrow starts here", "a.bytes()"),
                ("this use still needs the bytes", "Stdout.line(saved)"),
            ] {
                assert!(
                    err.labels()
                        .iter()
                        .any(|(span, text)| text == label && &stale[span.clone()] == site),
                    "{err:?}"
                );
            }
        }
    }
}
