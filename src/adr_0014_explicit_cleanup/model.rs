//! One allocation, two bindings and two shared views. The allocation and
//! the ownership bits are independent so the invariant can detect a leak
//! or duplicate owner. A view records its owner and the version of the bytes it saw.
use crate::{
    compiler::{compile, lower_source},
    data::{Body, Exit, Op},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Borrow { owner: usize, slot: usize },
    LastUse(usize),
    Clear(usize),
    Move,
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
    live: bool,
    owners: [bool; 2],
    version: bool,
    views: [Option<(usize, bool)>; 2],
    returned: bool,
}

const ENTRY: State = State {
    live: true,
    owners: [true, false],
    version: false,
    views: [None; 2],
    returned: false,
};

impl State {
    fn valid(self) -> bool {
        self.owners.iter().filter(|&&owns| owns).count() == usize::from(self.live)
            && self
                .views
                .iter()
                .flatten()
                .all(|&(i, version)| self.live && self.owners[i] && version == self.version)
            && !(self.returned && self.live)
    }

    fn permits(self, step: Step) -> bool {
        !self.returned
            && match step {
                Borrow { owner, slot } => self.owners[owner] && self.views[slot].is_none(),
                LastUse(slot) => self.views[slot].is_some(),
                Move => self.owners[0] && self.views == [None; 2],
                Clear(i) | Free(i) => self.owners[i] && self.views == [None; 2],
                Return => !self.owners.contains(&true),
            }
    }

    fn apply(mut self, step: Step) -> Self {
        match step {
            Borrow { owner, slot } => self.views[slot] = Some((owner, self.version)),
            LastUse(slot) => self.views[slot] = None,
            Clear(_) => self.version = !self.version,
            Move => self.owners = [false, true],
            Free(i) => {
                self.owners[i] = false;
                self.live = false;
            }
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
    ]) {
        if state.permits(step) {
            assert!(state.apply(step).valid(), "{state:?} {step:?}");
        }
    }
}

#[test]
fn ownership_model_each_permitted_step_preserves_unique_ownership_and_live_views() {
    assert!(ENTRY.valid());
    let views = [
        None,
        Some((0, false)),
        Some((1, false)),
        Some((0, true)),
        Some((1, true)),
    ];
    for live in [false, true] {
        for owners in [[false, false], [true, false], [false, true], [true, true]] {
            for version in [false, true] {
                for first in views {
                    for second in views {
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
    // A check of only the first slot would permit all three invalidations.
    let state = ENTRY
        .apply(Borrow { owner: 0, slot: 0 })
        .apply(Borrow { owner: 0, slot: 1 })
        .apply(LastUse(0));
    assert!(state.valid());
    for step in [Clear(0), Move, Free(0)] {
        assert!(!state.permits(step));
        assert!(!state.apply(step).valid());
        assert!(state.apply(LastUse(1)).permits(step));
    }
}

// Follow the selected arm through the join. The only possible guard
// is the third parameter. A conditional result moves a temporary into
// a common slot in each arm, so both instructions implement one move.
fn steps(body: &Body, mut flag: Option<bool>) -> Vec<Step> {
    let mut block = body.entry;
    let mut bindings = vec![body.locals.iter().next().unwrap().0];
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
                Op::Len(id) => LastUse(views.iter().position(|&v| v == id).unwrap()),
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
                Op::Free { buffer, .. } => Free(binding(buffer)),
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

fn check(source: &str, paths: &[(Option<bool>, Vec<Step>)]) -> bool {
    let graph = lower_source(source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
    for (flag, expected) in paths {
        assert_eq!(
            &steps(&graph.functions[0].body, *flag),
            expected,
            "{source}"
        );
    }
    let legal = paths.iter().all(|(_, path)| {
        let mut state = ENTRY;
        path.iter().all(|&step| {
            if !state.permits(step) {
                return false;
            }
            state = state.apply(step);
            true
        })
    });
    match compile(source) {
        Ok(program) => {
            assert!(legal, "accepted {source}");
            for (flag, expected) in paths {
                assert_eq!(&steps(&program.bodies[0], *flag), expected, "{source}");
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
    legal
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
                Clear(_) | LastUse(_) | Borrow { .. } => unreachable!(),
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
        counts[usize::from(check(&source, &[(None, expected)]))] += 1;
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
                counts[usize::from(check(&source, &paths))] += 1;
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
        counts[usize::from(check(&source, &paths))] += 1;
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
                    counts[usize::from(check(&source, &[(None, path)]))] += 1;
                }
            }
        }
    }
    assert_eq!(counts, [31, 23]);
}
