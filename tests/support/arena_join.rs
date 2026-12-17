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

pub struct Run {
    pub output: String,
    pub releases: String,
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

// Request indices 0 and 1 belong to a and b at entry. Index 2 is private
// to append until it has copied the old bytes and retired the old request.
#[derive(Clone, Debug)]
struct Storage {
    current: [Option<usize>; 2],
    live: [Option<usize>; 3], // allocator of each live request
    bytes: [String; 3],
    phase: Phase,
}

impl Storage {
    fn valid(&self, target: usize, case: &Case) -> bool {
        let mut expected = [None; 3];
        for (owner, &request) in self.current.iter().enumerate() {
            let replaced = self.phase == Phase::Cleanup && owner == target && owner != case.full;
            let Some(id) = request else {
                if self.phase != Phase::Cleanup {
                    return false;
                }
                continue;
            };
            let expected_id = if replaced { 2 } else { owner };
            if id != expected_id {
                return false;
            }
            expected[id] = Some(owner);
        }
        if matches!(self.phase, Phase::Copy | Phase::Retire) {
            expected[2] = Some(target);
        }
        self.live == expected
            && (self.phase != Phase::Retire || self.bytes[2] == self.bytes[target])
    }

    fn step(&mut self, action: Action, target: usize, case: &Case) -> bool {
        match (self.phase, action) {
            (Phase::Request, Action::Allocate(pool)) if pool == target => {
                if pool == case.full {
                    self.phase = Phase::Cleanup;
                } else {
                    self.live[2] = Some(pool);
                    self.phase = Phase::Copy;
                }
            }
            (Phase::Copy, Action::Copy) => {
                self.bytes[2] = self.bytes[self.current[target].unwrap()].clone();
                self.phase = Phase::Retire;
            }
            (Phase::Retire | Phase::Cleanup, Action::Release { request, pool })
                if self.live[request] == Some(pool) && self.current[pool] == Some(request) =>
            {
                if self.phase == Phase::Retire {
                    if pool != target {
                        return false;
                    }
                    self.current[target] = Some(2);
                    self.bytes[2].push('+');
                    self.phase = Phase::Cleanup;
                } else {
                    let next = case
                        .cleanup
                        .into_iter()
                        .find(|&i| self.current[i].is_some());
                    if next != Some(pool) {
                        return false;
                    }
                    self.current[pool] = None;
                }
                self.live[request] = None;
            }
            _ => return false,
        }
        true
    }
}

impl Case {
    pub fn run(&self, target: usize) -> Run {
        let mut state = Storage {
            current: [Some(0), Some(1)],
            live: [Some(0), Some(1), None],
            bytes: ["a".into(), "b".into(), String::new()],
            phase: Phase::Request,
        };
        let mut output = String::new();
        let mut releases = String::new();
        // Allocate, copy, retire, two deferred releases, then no successor.
        for _ in 0..=5 {
            assert!(state.valid(target, self), "{state:?}");
            let actions = [Action::Allocate(0), Action::Allocate(1), Action::Copy]
                .into_iter()
                .chain(
                    (0..3).flat_map(|request| [0, 1].map(|pool| Action::Release { request, pool })),
                );
            let mut successors = actions.filter_map(|action| {
                let mut next = state.clone();
                next.step(action, target, self).then_some((action, next))
            });
            let Some((action, next)) = successors.next() else {
                assert_eq!(state.live, [None; 3]);
                return Run { output, releases };
            };
            if let Some((other, _)) = successors.next() {
                panic!("both {action:?} and {other:?} allowed at {state:?}");
            }
            if next.phase == Phase::Copy {
                let mut early = next.clone();
                early.live[target] = None;
                assert!(
                    !early.valid(target, self),
                    "released the source before copying"
                );
            }
            if let Action::Release { request, .. } = action {
                releases.push(char::from(b'1' + request as u8));
            }
            if state.phase != Phase::Cleanup && next.phase == Phase::Cleanup {
                if self.full == target {
                    assert_eq!(next.live, state.live);
                    assert_eq!(next.current, state.current);
                    assert_eq!(next.bytes, state.bytes);
                }
                for owner in [target, 1 - target] {
                    output.push_str(&next.bytes[next.current[owner].unwrap()]);
                    output.push('\n');
                }
            }
            state = next;
        }
        panic!("growth did not finish: {state:?}")
    }
}
