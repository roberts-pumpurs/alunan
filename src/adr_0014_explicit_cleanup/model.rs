//! One allocation, two bindings and one shared view. The allocation and
//! the ownership bits are independent so the invariant can detect a leak
//! or duplicate owner. A view records the binding that must stay valid.
use crate::{
    compiler::{compile, lower_source},
    data::{Body, Exit, Op},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Borrow(usize),
    LastUse,
    Move,
    Free(usize),
    Return,
}
use Step::*;

const STEPS: [Step; 7] = [
    Borrow(0),
    Borrow(1),
    LastUse,
    Move,
    Free(0),
    Free(1),
    Return,
];

#[derive(Clone, Copy, Debug)]
struct State {
    live: bool,
    owners: [bool; 2],
    view: Option<usize>,
    returned: bool,
}

const ENTRY: State = State {
    live: true,
    owners: [true, false],
    view: None,
    returned: false,
};

impl State {
    fn valid(self) -> bool {
        self.owners.iter().filter(|&&owns| owns).count() == usize::from(self.live)
            && self.view.is_none_or(|i| self.live && self.owners[i])
            && !(self.returned && self.live)
    }

    fn permits(self, step: Step) -> bool {
        !self.returned
            && match step {
                Borrow(i) => self.owners[i] && self.view.is_none(),
                LastUse => self.view.is_some(),
                Move => self.owners[0] && self.view != Some(0),
                Free(i) => self.owners[i] && self.view != Some(i),
                Return => !self.owners.contains(&true),
            }
    }

    fn apply(mut self, step: Step) -> Self {
        match step {
            Borrow(i) => self.view = Some(i),
            LastUse => self.view = None,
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

#[test]
fn ownership_model_each_permitted_step_preserves_unique_ownership_and_live_views() {
    assert!(ENTRY.valid());
    for live in [false, true] {
        for owners in [[false, false], [true, false], [false, true], [true, true]] {
            for view in [None, Some(0), Some(1)] {
                for returned in [false, true] {
                    let state = State {
                        live,
                        owners,
                        view,
                        returned,
                    };
                    if !state.valid() {
                        continue;
                    }
                    for step in STEPS {
                        if state.permits(step) {
                            assert!(state.apply(step).valid(), "{state:?} {step:?}");
                        }
                    }
                }
            }
        }
    }
    // Remove only the live-view check on free. Its other preconditions
    // hold in this reachable state, but the next state has a dangling view.
    assert!(ENTRY.permits(Borrow(0)));
    let borrowed = ENTRY.apply(Borrow(0));
    assert!(borrowed.valid() && !borrowed.returned && borrowed.owners[0]);
    assert!(!borrowed.permits(Free(0)));
    assert!(!borrowed.apply(Free(0)).valid());
}

// The probe has one owned parameter, at most one move into b, and
// exactly one read of each declared view. Refuse an unfamiliar lowering.
fn steps(body: &Body) -> Vec<Step> {
    assert_eq!(body.blocks.len(), 1);
    let block = &body.blocks[body.entry];
    let mut bindings = vec![body.locals.iter().next().unwrap().0];
    let mut view = None;
    let mut steps = vec![];
    for inst in &block.instructions {
        let binding = |id| bindings.iter().position(|&b| b == id).unwrap();
        steps.push(match inst.op {
            Op::BufferView(owner) => {
                view = Some(inst.dest);
                Borrow(binding(owner))
            }
            Op::Len(id) if Some(id) == view => LastUse,
            Op::MoveBuffer(owner) => {
                assert_eq!(binding(owner), 0);
                bindings.push(inst.dest);
                Move
            }
            Op::Free { buffer, .. } => Free(binding(buffer)),
            _ => panic!("unexpected instruction at {:?}", body.sites[inst.site]),
        });
    }
    assert!(matches!(block.exit, Exit::Return(None)));
    steps.push(Return);
    steps
}

#[test]
fn ownership_model_straight_line_programs_match_before_and_after_erasure() {
    let mut counts = [0; 2];
    let mut pending = vec![Vec::new()];
    while let Some(path) = pending.pop() {
        let moved = path.contains(&Move);
        let borrowed = path.contains(&Borrow(0)) || path.contains(&Borrow(1));
        let unread = borrowed && !path.contains(&LastUse);
        let frees = path.iter().filter(|s| matches!(s, Free(_))).count();
        for step in STEPS {
            // Enforce only declaration order and the size of the fragment.
            // Let the model decide whether any binding is still usable.
            let include = match step {
                Borrow(i) => !borrowed && (i == 0 || moved),
                LastUse => unread,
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
        let mut source =
            "fn check<A>(a: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {\n"
                .to_owned();
        for step in &path {
            source.push_str(match step {
                Borrow(0) => "let v = a.bytes();\n",
                Borrow(1) => "let v = b.bytes();\n",
                LastUse => "discard v.len();\n",
                Move => "let b = move a;\n",
                Free(0) => "Buffer.free(move a, alloc);\n",
                Free(1) => "Buffer.free(move b, alloc);\n",
                _ => unreachable!(),
            });
        }
        source.push('}');
        let mut expected = path;
        expected.push(Return);
        let graph = lower_source(&source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
        assert_eq!(steps(&graph.functions[0].body), expected, "{source}");
        let mut state = ENTRY;
        let legal = expected.iter().all(|&step| {
            if !state.permits(step) {
                return false;
            }
            state = state.apply(step);
            true
        });
        counts[usize::from(legal)] += 1;
        match compile(&source) {
            Ok(program) => {
                assert!(legal, "accepted {source}");
                assert_eq!(steps(&program.bodies[0]), expected, "{source}");
            }
            Err(err) => {
                assert!(
                    !legal
                        && [
                            "moved buffer",
                            "without Buffer.free",
                            "invalidate borrowed bytes"
                        ]
                        .iter()
                        .any(|reason| err.message.contains(reason)),
                    "{source}\n{err:?}"
                );
            }
        }
    }
    assert_eq!(counts, [149, 5]);
}
