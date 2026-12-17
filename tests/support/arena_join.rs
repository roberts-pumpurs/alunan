pub const SOURCE: &str = include_str!("../programs/arena-join.alu");

pub struct Case {
    pub source: String,
    pub cleanup: [usize; 2],
    pub full: usize,
}

pub fn programs() -> Vec<Case> {
    let a = "defer Buffer.free(move a, left);";
    let b = "defer Buffer.free(move b, right);";
    let reversed = SOURCE.replace(&format!("{a}\n    {b}"), &format!("{b}\n    {a}"));
    let mut cases = Vec::new();
    for (source, cleanup) in [(SOURCE.to_owned(), [1, 0]), (reversed, [0, 1])] {
        let other = source
            .replace("first = Arena.fixed(2)", "first = Arena.fixed(3)")
            .replace("second = Arena.fixed(3)", "second = Arena.fixed(2)");
        for (full, source) in [source, other].into_iter().enumerate() {
            cases.push(Case {
                source,
                cleanup,
                full,
            });
        }
    }
    cases
}

const REPEATED: &str = include_str!("../programs/repeated-growth.alu");

pub fn repeated_programs() -> [(String, [usize; 2]); 2] {
    let a = "defer Buffer.free(move a, alloc);";
    let b = "defer Buffer.free(move b, alloc);";
    [
        (REPEATED.into(), [1, 0]),
        (
            REPEATED.replace(&format!("{a}\n    {b}"), &format!("{b}\n    {a}")),
            [0, 1],
        ),
    ]
}

pub struct Run {
    pub output: String,
    pub releases: String,
    pub trace: String,
}

struct Plan<'a> {
    target: usize,
    pools: [usize; 2],
    cleanup: [usize; 2],
    succeeds: &'a [bool],
}

impl Case {
    pub fn run(&self, target: usize) -> Run {
        Plan {
            target,
            pools: [0, 1],
            cleanup: self.cleanup,
            succeeds: &[self.full != target],
        }
        .run()
    }
}

pub const OUTCOMES: [[bool; 2]; 4] = [[true, true], [true, false], [false, true], [false, false]];

pub fn repeated(cleanup: [usize; 2], succeeds: [bool; 2]) -> Run {
    Plan {
        target: 0,
        pools: [0, 0],
        cleanup,
        succeeds: &succeeds,
    }
    .run()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Request,
    Copy,
    Retire,
    Cleanup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Allocate(usize),
    Copy,
    Release { request: usize, pool: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Allocation {
    request: usize,
    pool: usize,
    bytes: String,
}

// The owners and saved view name requests. A slot can serve a later request.
#[derive(Clone, Debug)]
struct Storage {
    current: [Option<usize>; 2],
    slots: [Option<Allocation>; 3],
    attempt: usize,
    phase: Phase,
}

impl Storage {
    fn slot(&self, request: usize) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|a| a.request == request))
    }

    fn read(&self, request: usize) -> Option<&str> {
        let block = self.slots.iter().flatten().find(|a| a.request == request)?;
        Some(&block.bytes)
    }

    fn replacement(&mut self) -> &mut Allocation {
        let request = 2 + self.attempt;
        self.slots
            .iter_mut()
            .flatten()
            .find(|a| a.request == request)
            .unwrap()
    }

    fn valid(&self, plan: &Plan) -> bool {
        let mut expected = [None; 4];
        let mut target_request = plan.target;
        let mut bytes = ["a", "b"][plan.target].to_string();
        for (i, &success) in plan.succeeds[..self.attempt].iter().enumerate() {
            if success {
                target_request = 2 + i;
                bytes.push(['+', '!'][i]);
            }
        }
        for (owner, &request) in self.current.iter().enumerate() {
            let Some(id) = request else {
                if self.phase != Phase::Cleanup {
                    return false;
                }
                continue;
            };
            let (wanted, content) = if owner == plan.target {
                (target_request, bytes.as_str())
            } else {
                (owner, ["a", "b"][owner])
            };
            if id != wanted || self.read(id) != Some(content) {
                return false;
            }
            expected[id] = Some(plan.pools[owner]);
        }
        if matches!(self.phase, Phase::Copy | Phase::Retire) {
            let pending = 2 + self.attempt;
            expected[pending] = Some(plan.pools[plan.target]);
            if self.phase == Phase::Retire && self.read(pending) != Some(&bytes) {
                return false;
            }
        }
        for a in self.slots.iter().flatten() {
            if expected[a.request].take() != Some(a.pool) {
                return false;
            }
        }
        expected == [None; 4]
    }

    fn finish_attempt(&mut self, plan: &Plan) {
        self.attempt += 1;
        self.phase = if self.attempt == plan.succeeds.len() {
            Phase::Cleanup
        } else {
            Phase::Request
        };
    }

    fn step(&mut self, action: Action, plan: &Plan) -> bool {
        let target = plan.target;
        let pending = 2 + self.attempt;
        match (self.phase, action) {
            (Phase::Request, Action::Allocate(pool)) if pool == plan.pools[target] => {
                if plan.succeeds[self.attempt] {
                    let free = self.slots.iter_mut().find(|s| s.is_none()).unwrap();
                    *free = Some(Allocation {
                        request: pending,
                        pool,
                        bytes: String::new(),
                    });
                    self.phase = Phase::Copy;
                } else {
                    self.finish_attempt(plan);
                }
            }
            (Phase::Copy, Action::Copy) => {
                let bytes = self.read(self.current[target].unwrap()).unwrap().to_owned();
                self.replacement().bytes = bytes;
                self.phase = Phase::Retire;
            }
            (Phase::Retire | Phase::Cleanup, Action::Release { request, pool }) => {
                let Some(slot) = self.slot(request) else {
                    return false;
                };
                let owner = if self.phase == Phase::Retire {
                    target
                } else {
                    plan.cleanup
                        .into_iter()
                        .find(|&i| self.current[i].is_some())
                        .unwrap()
                };
                if self.current[owner] != Some(request)
                    || self.slots[slot].as_ref().unwrap().pool != pool
                {
                    return false;
                }
                self.slots[slot] = None;
                if self.phase == Phase::Retire {
                    self.current[target] = Some(pending);
                    let suffix = ['+', '!'][self.attempt];
                    self.replacement().bytes.push(suffix);
                    self.finish_attempt(plan);
                } else {
                    self.current[owner] = None;
                }
            }
            _ => return false,
        }
        true
    }

    fn successor(&self, plan: &Plan) -> Option<(Action, Self)> {
        let actions = [Action::Allocate(0), Action::Allocate(1), Action::Copy]
            .into_iter()
            .chain(
                (0..2 + plan.succeeds.len())
                    .flat_map(|request| [0, 1].map(|pool| Action::Release { request, pool })),
            );
        let mut successors = actions.filter_map(|action| {
            let mut next = self.clone();
            next.step(action, plan).then_some((action, next))
        });

        let first = successors.next()?;
        if let Some((other, _)) = successors.next() {
            panic!("both {:?} and {other:?} allowed at {self:?}", first.0);
        }
        Some(first)
    }
}

impl Plan<'_> {
    fn run(&self) -> Run {
        use std::fmt::Write;
        let [a, b] = [0, 1].map(|i| {
            Some(Allocation {
                request: i,
                pool: self.pools[i],
                bytes: ["a", "b"][i].into(),
            })
        });
        let mut state = Storage {
            current: [Some(0), Some(1)],
            slots: [a, b, None],
            attempt: 0,
            phase: Phase::Request,
        };
        let saved = 1 - self.target;
        let mut output = String::new();
        let mut releases = String::new();
        let mut trace = String::from("alloc 1 1 0\nalloc 2 1 1\n");
        let mut owed = [true, true, false, false];
        // At most three steps per attempt, two defers, then no successor.
        for _ in 0..=3 * self.succeeds.len() + 2 {
            assert!(state.valid(self), "{state:?}");
            let Some((action, next)) = state.successor(self) else {
                assert_eq!(state.attempt, self.succeeds.len());
                assert_eq!(state.current, [None; 2]);
                assert_eq!(owed, [false; 4]);
                return Run {
                    output,
                    releases,
                    trace,
                };
            };
            match action {
                Action::Allocate(_) => {
                    let request = 2 + state.attempt;
                    let old = state.current[self.target].unwrap();
                    let size = 2 * state.read(old).unwrap().len();
                    if self.succeeds[state.attempt] {
                        owed[request] = true;
                        let slot = next.slot(request).unwrap();
                        writeln!(trace, "alloc {} {size} {slot}", request + 1).unwrap();
                        let mut early = next.clone();
                        early.slots[state.slot(old).unwrap()] = None;
                        assert!(!early.valid(self), "released the source before copying");
                    } else {
                        assert_eq!(next.slots, state.slots);
                        assert_eq!(next.current, state.current);
                        writeln!(trace, "fail {} {size}", request + 1).unwrap();
                    }
                }
                Action::Release { request, .. } => {
                    assert!(std::mem::take(&mut owed[request]));
                    releases.push(char::from(b'1' + request as u8));
                    writeln!(
                        trace,
                        "free {} {}",
                        request + 1,
                        state.slot(request).unwrap()
                    )
                    .unwrap();
                }
                Action::Copy => {}
            }
            if state.phase != Phase::Cleanup && next.phase == Phase::Cleanup {
                let current = next.current[self.target].unwrap();
                writeln!(output, "{}", next.read(current).unwrap()).unwrap();
                writeln!(output, "{}", next.read(saved).unwrap()).unwrap();
                if self.succeeds == [true, true] {
                    assert_eq!(next.slot(current), Some(0));
                    assert_eq!(next.read(0), None, "stale view survived slot reuse");
                }
            }
            state = next;
        }
        panic!("growth did not finish: {state:?}")
    }
}
