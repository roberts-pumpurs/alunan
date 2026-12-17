//! Test-only comparison on the common subset, without numerical guards,
//! partial writes or conditional lifetime contracts.
use crate::{
    adr_0054_borrow_conditions::Proofs,
    compiler::{Graphs, lower_source},
    data::*,
    diagnostic::Error,
};
use polonius_engine::{Algorithm, AllFacts, Atom, FactTypes, Output};
use std::time::Instant;

macro_rules! atom {
    ($name:ident) => {
        #[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        struct $name(usize);
        impl From<usize> for $name {
            fn from(n: usize) -> Self {
                Self(n)
            }
        }
        impl From<$name> for usize {
            fn from(id: $name) -> usize {
                id.0
            }
        }
        impl Atom for $name {
            fn index(self) -> usize {
                self.0
            }
        }
    };
}

atom!(Point);
atom!(Loan);
atom!(Origin);
atom!(Var);
atom!(Path);

#[derive(Clone, Copy, Debug)]
struct Ids;
impl FactTypes for Ids {
    type Point = Point;
    type Loan = Loan;
    type Origin = Origin;
    type Variable = Var;
    type Path = Path;
}

type Facts = AllFacts<Ids>;

fn id(x: LocalId) -> usize {
    x.into_raw().into_u32() as usize
}

struct Translation {
    facts: Facts,
    spans: Vec<Span>,
    loans: Vec<(LocalId, Point)>,
}

impl Translation {
    fn new(body: &Body) -> Self {
        let mut facts = Facts::default();
        let mut starts = la_arena::ArenaMap::new();
        let mut spans = vec![];
        let mut loans = vec![];
        let mut writes = vec![];
        for (block, code) in body.blocks.iter() {
            starts.insert(block, Point(spans.len()));
            spans.extend(code.instructions.iter().map(|i| body.sites[i.site].clone()));
            spans.push(body.sites[code.site].clone());
        }
        let view = |x: LocalId| body.locals[x].0 == Ty::Bytes;
        for (x, _) in body.locals.iter().filter(|(x, _)| view(*x)) {
            facts
                .use_of_var_derefs_origin
                .push((Var(id(x)), Origin(id(x))));
        }
        for (block, code) in body.blocks.iter() {
            let mut point = starts[block];
            for inst in &code.instructions {
                let x = inst.dest;
                if view(x) {
                    facts.var_defined_at.push((Var(id(x)), point));
                }
                let mut read = |source: LocalId| {
                    if view(source) {
                        facts.var_used_at.push((Var(id(source)), point));
                    }
                };
                match &inst.op {
                    Op::Copy(src) | Op::Slice(src, ..) if view(*src) => {
                        read(*src);
                        facts
                            .subset_base
                            .push((Origin(id(*src)), Origin(id(x)), point));
                    }
                    Op::BufferView(src) | Op::Slice(src, ..) => {
                        let loan = Loan(loans.len());
                        loans.push((*src, point));
                        facts.loan_issued_at.push((Origin(id(x)), loan, point));
                    }
                    Op::Clear(Place {
                        local: src,
                        field: None,
                    })
                    | Op::Free { buffer: src, .. }
                    | Op::Read(src)
                    | Op::FileRead(.., src) => writes.push((*src, point)),
                    Op::Append {
                        buffer:
                            Place {
                                local: buffer,
                                field: None,
                            },
                        bytes,
                        ..
                    } => {
                        read(*bytes);
                        writes.push((*buffer, point));
                    }
                    Op::Rust(_, args) => {
                        for &src in args {
                            read(src);
                            if body.locals[src].0 == Ty::ByteArray {
                                writes.push((src, point));
                            }
                        }
                    }
                    Op::Call(target, args, _) => {
                        assert!(!view(x), "returned sources outside the comparison");
                        if let Target::Function(call) = target {
                            for provider in &call.providers {
                                if let crate::effects::Provider::Local(slot) = *provider {
                                    for &capture in &body.installations[slot].captures {
                                        read(capture);
                                    }
                                }
                            }
                        }
                        for &src in args {
                            read(src);
                            if matches!(body.locals[src].0, Ty::ByteArray | Ty::Buffer(_)) {
                                writes.push((src, point));
                            }
                        }
                    }
                    Op::MatchesPath(pattern, name) => {
                        read(*pattern);
                        read(*name);
                    }
                    Op::Len(src)
                    | Op::CheckLive(src)
                    | Op::OpenFile { path: src, .. }
                    | Op::FileAppend(_, src)
                    | Op::FileAppendSome(_, src)
                    | Op::Write(_, src)
                    | Op::Index(src, _)
                    | Op::CheckPredicate(src, ..) => read(*src),
                    Op::Array(..)
                    | Op::EmptyBuffer
                    | Op::Constant(_)
                    | Op::Bytes(_)
                    | Op::Copy(_)
                    | Op::Take(_)
                    | Op::IsCase(..)
                    | Op::Not(_)
                    | Op::Binary(..)
                    | Op::FloatBinary(..)
                    | Op::ReserveRelease(_)
                    | Op::CheckEscape(..)
                    | Op::CheckRead(..)
                    | Op::Ok(_)
                    | Op::Failure(_) => {}
                    _ => panic!(
                        "unsupported reference instruction at {:?}",
                        body.sites[inst.site]
                    ),
                }
                let next = Point(point.0 + 1);
                facts.cfg_edge.push((point, next));
                point = next;
            }
            if let Exit::Return(Some(x)) = code.exit
                && view(x)
            {
                facts.var_used_at.push((Var(id(x)), point));
            }
            for next in code.exit.successors() {
                facts.cfg_edge.push((point, starts[next]));
            }
        }
        for (owner, point) in writes {
            for (index, &(root, _)) in loans.iter().enumerate() {
                if root == owner {
                    facts.loan_invalidated_at.push((point, Loan(index)));
                }
            }
        }
        Self {
            facts,
            spans,
            loans,
        }
    }

    fn conflicts(&self, algorithm: Algorithm) -> Vec<(Span, Span)> {
        let out = Output::compute(&self.facts, algorithm, false);
        assert!(out.move_errors.is_empty() && out.subset_errors.is_empty());
        let mut errors = vec![];
        for (point, loans) in out.errors {
            for loan in loans {
                let (_, origin) = self.loans[loan.0];
                errors.push((self.spans[point.0].clone(), self.spans[origin.0].clone()));
            }
        }
        errors.sort_by_key(|(site, loan)| (site.start, loan.start));
        errors
    }
}

fn direct<const PRUNE: bool>(graph: &Graphs, i: usize) -> Option<Error> {
    let mut proofs = Proofs {
        signature: &graph.signatures[i],
        cache: None,
        remaining: crate::constraints::BUDGET,
        trace: false,
    };
    super::analyze::<PRUNE>(
        &graph.functions[i].body,
        &mut proofs,
        &graph.signatures,
        &graph.defs.services,
        &graph.defs.aliases,
    )
    .err()
}

const GREP: &str = include_str!("../../examples/grep.alu");
fn edited(clear_first: bool) -> String {
    let edit = if clear_first { "pending.clear();" } else { "" };
    GREP.replace(
        "if report(line, pattern)?",
        &format!("let child = &line[0..line.len()]; {edit} if report(child, pattern)?"),
    )
}

fn cases() -> Vec<(String, Option<(&'static str, &'static str)>)> {
    let bound = "fn sample(bytes: Bytes, run: Bool) -> Unit { discard bytes.len(); }
        fn invoke(action: fn(Bool) -> Unit) -> Unit { action(true); }
        fn test<A>(buffer: &mut Buffer<A>) -> Unit {
            let line = buffer.bytes();
            invoke(bind(sample, line));
            buffer.clear();
        }";
    let looped = "fn test<A>(buffer: &mut Buffer<A>) -> Unit {
        let line = buffer.bytes();
        let mut i = 0;
        while i < 2 { discard line.len(); buffer.clear(); i += 1; }
    }";
    let mut cases = vec![
        (bound.to_owned(), None),
        (
            bound.replace("invoke(bind", "buffer.clear(); invoke(bind"),
            Some(("buffer.clear()", "buffer.bytes()")),
        ),
        (GREP.to_owned(), None),
        (
            GREP.replace(
                "if report(line, pattern)?",
                "pending.clear(); if report(line, pattern)?",
            ),
            Some(("pending.clear()", "pending.bytes()")),
        ),
        (
            "fn stale<A>(buffer: &mut Buffer<A>) -> Unit {
                let line = buffer.bytes();
                buffer.clear();
                let alias = line;
            }"
            .to_owned(),
            Some(("buffer.clear()", "buffer.bytes()")),
        ),
        (edited(false), None),
        (edited(true), Some(("pending.clear()", "pending.bytes()"))),
        (
            looped.to_owned(),
            Some(("buffer.clear()", "buffer.bytes()")),
        ),
        (
            looped
                .replace("let line = buffer.bytes();", "")
                .replace("discard line", "let line = buffer.bytes(); discard line"),
            None,
        ),
    ];
    // Unroll the same read and clear to isolate the back edge. Only a
    // second read of the original view depends on the previous trip.
    for trips in 0..=2 {
        for renew in [false, true] {
            let mut source = "fn test<A>(buffer: &mut Buffer<A>) -> Unit {".to_owned();
            if !renew {
                source.push_str("let saved = buffer.bytes();");
            }
            for i in 0..trips {
                let view = if renew { "buffer.bytes()" } else { "saved" };
                source.push_str(&format!(
                    "let line{i} = {view}; discard line{i}.len(); buffer.clear();"
                ));
            }
            source.push('}');
            let conflict = (!renew && trips == 2).then_some(("buffer.clear()", "buffer.bytes()"));
            cases.push((source, conflict));
        }
    }
    cases
}

#[test]
fn live_views_preserve_diagnostics_on_source_programs() {
    let mut functions = 0;
    for dir in ["examples", "tests/programs"] {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "alu") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            let Ok(graph) = lower_source(&src) else {
                continue;
            };
            for (i, sig) in graph.signatures.iter().enumerate() {
                assert_eq!(
                    direct::<true>(&graph, i),
                    direct::<false>(&graph, i),
                    "{path:?} {}",
                    sig.name
                );
                functions += 1;
            }
        }
    }
    assert!(functions > 100);
    println!("compared {functions} function graphs");
}

#[test]
fn polonius_matches_the_borrow_and_access_on_typed_graphs() {
    for (case, (src, expected)) in cases().into_iter().enumerate() {
        let graph = lower_source(&src).unwrap();
        let mut found = vec![];
        for (i, function) in graph.functions.iter().enumerate() {
            let translation = Translation::new(&function.body);
            let actual = direct::<true>(&graph, i).map(|err| {
                let origin = err
                    .labels()
                    .iter()
                    .find(|(_, s)| s == "borrow starts here")
                    .unwrap()
                    .0
                    .clone();
                (err.span, origin)
            });
            for algorithm in [Algorithm::Hybrid, Algorithm::DatafrogOpt, Algorithm::Naive] {
                assert_eq!(
                    translation.conflicts(algorithm),
                    actual.as_slice(),
                    "{case} {} {algorithm:?}",
                    graph.signatures[i].name
                );
            }
            if let Some((site, origin)) = actual {
                found.push((&src[site], &src[origin]));
            }
        }
        assert_eq!(found, expected.as_slice(), "{case}");
    }
}

#[test]
fn polonius_loses_the_error_without_the_subslice_dependency() {
    let source = edited(true);
    let graph = lower_source(&source).unwrap();
    let i = graph
        .signatures
        .iter()
        .position(|f| f.name == "search")
        .unwrap();
    let mut tx = Translation::new(&graph.functions[i].body);
    assert_eq!(tx.conflicts(Algorithm::Hybrid).len(), 1);
    let edges = tx.facts.subset_base.len();
    tx.facts
        .subset_base
        .retain(|(_, _, p)| &source[tx.spans[p.0].clone()] != "&line[0..line.len()]");
    assert_eq!(tx.facts.subset_base.len(), edges - 1);
    assert!(tx.conflicts(Algorithm::Hybrid).is_empty());
}

#[test]
#[ignore = "timing comparison, run in release mode"]
fn polonius_cost() {
    for (name, src, all) in [
        ("grep", GREP.to_owned(), true),
        ("edit-safe", edited(false), false),
        ("edit-conflict", edited(true), false),
    ] {
        let graph = lower_source(&src).unwrap();
        let indices = graph
            .signatures
            .iter()
            .enumerate()
            .filter_map(|(i, f)| (all || f.name == "search").then_some(i))
            .collect::<Vec<_>>();
        let mut points = 0;
        let mut loans = 0;
        for &i in &indices {
            let tx = Translation::new(&graph.functions[i].body);
            points += tx.spans.len();
            loans += tx.loans.len();
        }
        let mut samples: [Vec<_>; 4] = Default::default();
        for round in 0..=61 {
            for turn in 0..4 {
                let mode = (round + turn) % 4;
                let start = Instant::now();
                for &i in &indices {
                    let diagnostic = if mode == 0 {
                        direct::<true>(&graph, i)
                    } else if mode == 3 {
                        direct::<false>(&graph, i)
                    } else {
                        let tx = Translation::new(&graph.functions[i].body);
                        let method = if mode == 1 {
                            Algorithm::Hybrid
                        } else {
                            Algorithm::DatafrogOpt
                        };
                        tx.conflicts(method).into_iter().next().map(|(site, loan)| {
                            Error::new(site, "exclusive access would invalidate borrowed bytes")
                                .related(loan, "borrow starts here")
                        })
                    };
                    std::hint::black_box(diagnostic.map(|e| e.render("grep.alu", &src)));
                }
                let elapsed = start.elapsed().as_nanos();
                if round > 0 {
                    samples[mode].push(elapsed);
                }
            }
        }
        let micros = samples.map(|mut times| {
            times.sort_unstable();
            times[30] as f64 / 1000.0
        });
        println!(
            "{name}: {} functions, {points} points, {loans} loans, median us [direct, Hybrid, DatafrogOpt, unpruned] = {micros:?}",
            indices.len()
        );
    }
}
