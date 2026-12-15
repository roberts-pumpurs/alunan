//! One loan conflict or index violation. A graph starts immediately after a possible
//! invalidation. For a bounds check the read is immediate.
use std::time::Instant;
use z3::{
    SatResult, Solver,
    ast::{Bool, Int},
};

#[derive(Clone, Copy)]
enum Step {
    Read,
    Stop, // return, or overwrite the view before using the old value
    Next(&'static [usize]),
}

#[derive(Clone, Copy)]
enum Fact {
    Flag(&'static str, bool),
    Lt(&'static str, &'static str),
    Le(&'static str, &'static str),
    AddLe(&'static str, &'static str, &'static str),
    LeAdd(&'static str, &'static str, &'static str),
}

struct Case {
    name: &'static str,
    graph: &'static [Step],
    // Independent facts known before the access, plus the potential violation.
    facts: &'static [Fact],
    expected: SatResult,
}

fn cases() -> Vec<Case> {
    use Fact::*;
    use SatResult::*;
    use Step::*;
    vec![
        Case {
            name: "after last use",
            graph: &[Stop],
            facts: &[],
            expected: Unsat,
        },
        Case {
            name: "before report",
            graph: &[Read],
            facts: &[],
            expected: Sat,
        },
        Case {
            name: "loop replaces view",
            graph: &[Next(&[1, 2]), Stop, Stop],
            facts: &[],
            expected: Unsat,
        },
        Case {
            name: "cycle without read",
            graph: &[Next(&[1]), Next(&[0, 2]), Stop],
            facts: &[],
            expected: Unsat,
        },
        Case {
            name: "read on next iteration",
            graph: &[Next(&[1]), Next(&[0, 2]), Read],
            facts: &[],
            expected: Sat,
        },
        Case {
            name: "same flag",
            graph: &[Read],
            facts: &[Flag("left", false), Flag("left", true)],
            expected: Unsat,
        },
        Case {
            name: "different flag",
            graph: &[Read],
            facts: &[Flag("left", false), Flag("other", true)],
            expected: Sat,
        },
        Case {
            name: "opposite comparisons",
            graph: &[Read],
            facts: &[Lt("i", "mid"), Le("mid", "i")],
            expected: Unsat,
        },
        Case {
            name: "equality allowed",
            graph: &[Read],
            facts: &[Le("i", "mid"), Le("mid", "i")],
            expected: Sat,
        },
        Case {
            name: "transitive",
            graph: &[Read],
            facts: &[Lt("i", "mid"), Le("mid", "lower"), Le("lower", "i")],
            expected: Unsat,
        },
        Case {
            name: "missing link",
            graph: &[Read],
            facts: &[Lt("i", "mid"), Le("lower", "i")],
            expected: Sat,
        },
        Case {
            name: "reassigned index",
            graph: &[Read],
            facts: &[Lt("i", "mid"), Le("mid", "next")],
            expected: Sat,
        },
        Case {
            name: "grep offset",
            graph: &[Read],
            facts: &[
                AddLe("start", "pattern", "n"),
                Lt("i", "pattern"),
                LeAdd("n", "start", "i"),
            ],
            expected: Unsat,
        },
        Case {
            name: "grep allows one past the end",
            graph: &[Read],
            facts: &[
                AddLe("start", "pattern", "n"),
                Le("i", "pattern"),
                LeAdd("n", "start", "i"),
            ],
            expected: Sat,
        },
    ]
}

// Can a read of this view still happen before a replacement or exit?
fn live(graph: &[Step]) -> bool {
    let mut visited = vec![false; graph.len()];
    let mut work = vec![0];
    while let Some(p) = work.pop() {
        if std::mem::replace(&mut visited[p], true) {
            continue;
        }
        match graph[p] {
            Step::Read => return true,
            Step::Stop => {}
            Step::Next(edges) => work.extend_from_slice(edges),
        }
    }
    false
}

// A shortest path to a read in this fixed graph visits at most n distinct points.
// Starting with no reads prevents a cycle from justifying its own liveness.
fn symbolic_live(graph: &[Step]) -> Bool {
    let mut prev = vec![Bool::from_bool(false); graph.len()];
    for _ in 0..graph.len() {
        prev = graph
            .iter()
            .map(|step| match step {
                Step::Read => Bool::from_bool(true),
                Step::Stop => Bool::from_bool(false),
                Step::Next(edges) => Bool::or(&edges.iter().map(|&p| &prev[p]).collect::<Vec<_>>()),
            })
            .collect();
    }
    prev.swap_remove(0)
}

// A chain from b back to a contradicts a < b. Ignore sums and leave all
// remaining questions to Z3.
fn strict_cycle(facts: &[Fact]) -> bool {
    for &fact in facts {
        let Fact::Lt(a, b) = fact else { continue };
        let mut work = vec![b];
        let mut seen = Vec::new();
        while let Some(x) = work.pop() {
            if x == a {
                return true;
            }
            if seen.contains(&x) {
                continue;
            }
            seen.push(x);
            for &edge in facts {
                match edge {
                    Fact::Lt(u, v) | Fact::Le(u, v) if u == x => work.push(v),
                    _ => {}
                }
            }
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Solver,
    Graph,
    GraphAndOrder,
}

fn direct(case: &Case, mode: Mode) -> Option<SatResult> {
    if mode == Mode::Solver {
        return None;
    }
    if !live(case.graph) {
        return Some(SatResult::Unsat);
    }
    let mut numeric = false;
    for fact in case.facts {
        match fact {
            Fact::Flag(id, value) => {
                if case
                    .facts
                    .iter()
                    .any(|other| matches!(other, Fact::Flag(k,v) if k == id && v != value))
                {
                    return Some(SatResult::Unsat);
                }
            }
            _ => numeric = true,
        }
    }
    if mode == Mode::GraphAndOrder && strict_cycle(case.facts) {
        return Some(SatResult::Unsat);
    }
    // The Boolean inputs are independent and every path after the access is feasible.
    (!numeric).then_some(SatResult::Sat)
}

fn query(solver: &Solver, case: &Case, include_flow: bool) -> SatResult {
    let mut terms = Vec::new();
    if include_flow {
        terms.push(symbolic_live(case.graph));
    }
    let mut unsigned = |name: &'static str| {
        let v = Int::new_const(name);
        terms.push(v.ge(0));
        terms.push(v.le(Int::from_u64(u64::MAX)));
        v
    };
    let mut predicates = Vec::new();
    for &fact in case.facts {
        predicates.push(match fact {
            Fact::Flag(name, value) => {
                let b = Bool::new_const(name);
                if value { b } else { b.not() }
            }
            Fact::Lt(a, b) => unsigned(a).lt(unsigned(b)),
            Fact::Le(a, b) => unsigned(a).le(unsigned(b)),
            Fact::AddLe(a, b, c) => (unsigned(a) + unsigned(b)).le(unsigned(c)),
            Fact::LeAdd(a, b, c) => unsigned(a).le(unsigned(b) + unsigned(c)),
        });
    }
    terms.extend(predicates);
    solver.check_assumptions(&terms)
}

fn batch(inputs: &[Case], mode: Mode) -> usize {
    let mut solver = None;
    let mut queries = 0;
    for case in inputs {
        let result = direct(case, mode).unwrap_or_else(|| {
            queries += 1;
            query(
                solver.get_or_insert_with(Solver::new),
                case,
                mode == Mode::Solver,
            )
        });
        assert_eq!(result, case.expected, "{}", case.name);
    }
    queries
}

fn main() {
    println!("Z3 {}", z3::full_version());
    let inputs = cases();
    for case in &inputs {
        println!(
            "{}: {:?}, graph {:?}, graph and order {:?}",
            case.name,
            case.expected,
            direct(case, Mode::Graph),
            direct(case, Mode::GraphAndOrder)
        );
    }
    for mode in [Mode::Solver, Mode::Graph, Mode::GraphAndOrder] {
        let count = batch(&inputs, mode);
        let mut samples = [0; 31];
        for t in &mut samples {
            let start = Instant::now();
            assert_eq!(batch(&inputs, mode), count);
            *t = start.elapsed().as_nanos();
        }
        samples.sort_unstable();
        println!(
            "{mode:?}: {count} calls, median {:.1} µs",
            samples[15] as f64 / 1000.
        );
    }
}

#[test]
fn all_strategies_match_the_expected_conflicts() {
    let inputs = cases();
    for mode in [Mode::Solver, Mode::Graph, Mode::GraphAndOrder] {
        batch(&inputs, mode);
    }
}

#[test]
fn exhausted_solver_budget_is_inconclusive() {
    let inputs = cases();
    let limited = Solver::new();
    let mut params = z3::Params::new();
    params.set_u32("rlimit", 1);
    limited.set_params(&params).unwrap();
    let transitive = inputs.iter().find(|c| c.name == "transitive").unwrap();
    assert_eq!(query(&limited, transitive, false), SatResult::Unknown);
}

#[test]
fn three_point_liveness_agrees_with_symbolic_reachability() {
    use Step::*;
    let choices = [
        Stop,
        Read,
        Next(&[0]),
        Next(&[1]),
        Next(&[2]),
        Next(&[0, 1]),
        Next(&[0, 2]),
        Next(&[1, 2]),
        Next(&[0, 1, 2]),
    ];
    let solver = Solver::new();
    for a in choices {
        for b in choices {
            for c in choices {
                let graph = [a, b, c];
                let expected = if live(&graph) {
                    SatResult::Sat
                } else {
                    SatResult::Unsat
                };
                assert_eq!(solver.check_assumptions(&[symbolic_live(&graph)]), expected);
            }
        }
    }
}

#[test]
fn strict_cycles_match_all_three_variable_orderings() {
    // All six ordered pairs. Each is absent, strict or non-strict.
    let pairs = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
    let names = ["i", "j", "k"];
    for mut encoding in 0..3_usize.pow(6) {
        let ops = pairs.map(|_| {
            let op = encoding % 3;
            encoding /= 3;
            op
        });
        let facts: Vec<_> = pairs
            .iter()
            .zip(ops)
            .filter_map(|(&(i, j), op)| match op {
                1 => Some(Fact::Lt(names[i], names[j])),
                2 => Some(Fact::Le(names[i], names[j])),
                _ => None,
            })
            .collect();
        // Three ranks represent every weak ordering of three integers.
        let possible = (0..27).any(|n| {
            let value = [n % 3, n / 3 % 3, n / 9];
            pairs.iter().zip(ops).all(|(&(i, j), op)| match op {
                1 => value[i] < value[j],
                2 => value[i] <= value[j],
                _ => true,
            })
        });
        assert_eq!(strict_cycle(&facts), !possible, "{ops:?}");
    }
}
