//! Compare direct and Salsa move checking on the same lowered functions.
use crate::{
    compiler::{Graphs, lower_source},
    data::{BlockId, Body},
    diagnostic::Error,
    moves::{self, Conflict, Step},
};
use salsa::{Database, DatabaseImpl, Setter};
use std::collections::{HashMap, HashSet};

#[derive(PartialEq, Eq)]
struct Flow {
    entry: BlockId,
    blocks: Vec<(Vec<Step>, Vec<BlockId>)>,
}

impl Flow {
    fn new(body: &Body) -> Self {
        let blocks = body
            .blocks
            .iter()
            .map(|(id, block)| {
                (
                    moves::steps(body, id).collect(),
                    block.exit.successors().collect(),
                )
            })
            .collect();
        Self {
            entry: body.entry,
            blocks,
        }
    }
}

#[salsa::input]
struct Function {
    #[returns(ref)]
    flow: Flow,
}

thread_local! {
    static RUNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[salsa::tracked(returns(copy))]
fn check_moves(db: &dyn Database, function: Function) -> Option<Conflict> {
    RUNS.set(RUNS.get() + 1);
    let flow = function.flow(db);
    moves::analyze(flow.entry, |id| {
        let (steps, successors) = &flow.blocks[id.into_raw().into_u32() as usize];
        (steps.iter().copied(), successors.iter().copied())
    })
}

#[derive(Default)]
struct Session {
    db: DatabaseImpl,
    names: HashMap<String, Function>,
}

impl Session {
    fn check(&mut self, graphs: &Graphs) -> Vec<Error> {
        // Only a unique name can match a previous declaration. Specialized
        // copies with the same name get fresh inputs on every revision.
        let mut unique = HashSet::new();
        let duplicates = graphs
            .signatures
            .iter()
            .map(|s| s.name.as_str())
            .filter(|&name| !unique.insert(name))
            .collect::<HashSet<_>>();
        let mut current = HashMap::new();
        let mut errors = vec![];
        for (sig, function) in graphs.signatures.iter().zip(&graphs.functions) {
            let flow = Flow::new(&function.body);
            let input = match self.names.remove(&sig.name) {
                Some(input) if !duplicates.contains(sig.name.as_str()) => {
                    if input.flow(&self.db) != &flow {
                        input.set_flow(&mut self.db).to(flow);
                    }
                    input
                }
                _ => Function::new(&self.db, flow),
            };
            if !duplicates.contains(sig.name.as_str()) {
                current.insert(sig.name.clone(), input);
            }
            if let Some(problem) = check_moves(&self.db, input) {
                errors.push(problem.diagnostic(&function.body));
            }
        }
        self.names = current;
        errors
    }
}

fn direct(graphs: &Graphs) -> Vec<Error> {
    graphs
        .functions
        .iter()
        .filter_map(|f| moves::check(&f.body).err())
        .collect()
}

const GREP: &str = include_str!("../examples/grep.alu");
const STALE: &str = include_str!("../tests/programs/struct-after-move.alu");

#[test]
fn incremental_moves_refresh_both_labels_and_recheck_after_repair_or_rename() {
    let mut session = Session::default();
    let mut check = |source: &str, count: usize| {
        let graphs = lower_source(source).unwrap();
        RUNS.set(0);
        let errors = session.check(&graphs);
        assert_eq!(RUNS.get(), count, "{source}");
        assert_eq!(errors, direct(&graphs));
        if let [error] = &errors[..] {
            assert_eq!(error.span.start, source.rfind("number.value").unwrap());
            assert_eq!(
                error.labels()[0].0.start,
                source.find("move number").unwrap()
            );
        }
        errors.len()
    };
    assert_eq!(check(STALE, 2), 1);
    let shifted = format!(
        "// line\n{}",
        STALE.replace("number.value", "// shift\n    number.value")
    );
    assert_eq!(check(&shifted, 0), 1);
    let repaired = shifted.replace(
        "consume(move number)",
        "let saved = copy number; consume(move saved)",
    );
    assert_eq!(check(&repaired, 1), 0);
    assert_eq!(check(&repaired.replace("stale", "fresh"), 1), 0);
    assert_eq!(check(STALE, 1), 1);
    assert_eq!(check(STALE.split("fn stale").next().unwrap(), 0), 0);
    assert_eq!(check(STALE, 1), 1);
    assert_eq!(check(GREP, 6), 0);
    assert_eq!(check(&format!("// shift\n{GREP}"), 0), 0);
    assert_eq!(
        check(&GREP.replace("start <=", "start == 0 && start <="), 1),
        0
    );
}

#[test]
fn incremental_moves_agree_with_the_direct_checker_on_every_lowerable_program() {
    let mut count = 0;
    for root in ["examples", "tests/programs"] {
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "alu") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let Ok(first) = lower_source(&source) else {
                continue;
            };
            let mut session = Session::default();
            assert_eq!(session.check(&first), direct(&first), "{path:?}");
            let shifted = lower_source(&format!("// shifted\n{source}")).unwrap();
            assert_eq!(session.check(&shifted), direct(&shifted), "{path:?}");
            count += first.functions.len();
        }
    }
    assert!(count > 500);
    println!("compared {count} move graphs before and after a line shift");
}

#[test]
#[ignore = "timing comparison, run in release mode"]
fn move_query_cost() {
    use std::{hint::black_box, time::Instant};
    let prefix = GREP.replace("start <=", "start == 0 && start <=");
    let fixed = STALE.replace(
        "consume(move number)",
        "let saved = copy number; consume(move saved)",
    );
    for (name, first, second) in [
        ("grep unchanged", GREP, GREP),
        ("grep prefix", GREP, &prefix),
        ("use after move", STALE, &fixed),
    ] {
        let a = lower_source(first).unwrap();
        let b = lower_source(second).unwrap();
        let mut session = Session::default();
        assert_eq!(session.check(&a), direct(&a));
        let mut times = [vec![], vec![], vec![], vec![]];
        for i in 0..111 {
            let graphs = if i % 2 == 0 { &b } else { &a };
            let expected = direct(graphs);
            for j in 0..4 {
                let mode = (i + j) % 4;
                let start = Instant::now();
                let errors = match mode {
                    0 => direct(black_box(graphs)),
                    1 => black_box(graphs)
                        .functions
                        .iter()
                        .filter_map(|f| moves::check_flow(&f.body).err())
                        .collect(),
                    2 => session.check(black_box(graphs)),
                    _ => Session::default().check(black_box(graphs)),
                };
                let elapsed = start.elapsed().as_nanos();
                assert_eq!(errors, expected);
                if i >= 10 {
                    times[mode].push(elapsed);
                }
            }
        }
        let ns = times.map(|mut samples| {
            samples.sort_unstable();
            samples[50]
        });
        println!("{name} ns [direct, all bodies, reused db, fresh db] {ns:?}");
    }
}
