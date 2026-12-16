use super::*;
use std::{collections::HashMap, hint::black_box, time::Instant};

fn locations(body: &Body) -> impl Iterator<Item = SiteId> + '_ {
    body.blocks
        .values()
        .flat_map(|b| b.instructions.iter().map(|i| i.site).chain([b.site]))
}

#[test]
fn source_sites_follow_an_edit_through_specialization_and_tail_calls() {
    let prefix = "// Δ shifted\n";
    for source in [
        include_str!("../../examples/grep.alu"),
        include_str!("../../tests/programs/finish-error-unions.alu"),
        include_str!("../../tests/programs/countdown.alu"),
        include_str!("../../tests/programs/loop-progress.alu"),
        include_str!("../../tests/programs/policy-generic.alu"),
    ] {
        let before = crate::compiler::compile(source).unwrap();
        let after = crate::compiler::compile(&format!("{prefix}{source}")).unwrap();
        assert_eq!(before.bodies.len(), after.bodies.len());
        for (i, body) in before.bodies.iter().enumerate() {
            let other = &after.bodies[i];
            assert!(locations(body).eq(locations(other)));
            for site in locations(body) {
                let range = &body.sites[site];
                if before.signatures[i].name.starts_with("finish<") {
                    assert!(source[range.clone()].starts_with("finish("));
                }
                assert_eq!(
                    other.sites[site],
                    range.start + prefix.len()..range.end + prefix.len(),
                    "{}",
                    before.signatures[i].name
                );
            }
        }
    }
}

fn corpus() -> (Vec<Vec<Span>>, usize) {
    let mut stored = 0;
    let mut bodies = Vec::new();
    for dir in ["examples", "tests/programs"] {
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for path in files {
            if path.extension().is_none_or(|s| s != "alu") {
                continue;
            }
            let source = std::fs::read_to_string(path).unwrap();
            let Ok(graphs) = crate::compiler::lower_source(&source) else {
                continue;
            };
            for function in graphs.functions {
                let body = &function.body;
                stored += body.sites.0.len();
                bodies.push(locations(body).map(|id| body.sites[id].clone()).collect());
            }
        }
    }
    (bodies, stored)
}

#[derive(Clone, Copy)]
enum Strategy {
    Dense,
    Recent(usize),
    Interned,
}

fn measure(input: &[Vec<Span>], strategy: Strategy) -> (usize, usize) {
    let mut bytes = 0;
    let mut checksum = 0;
    for spans in input {
        let mut table = Sites::default();
        let mut index = HashMap::new();
        let ids = spans
            .iter()
            .map(|span| match strategy {
                Strategy::Dense => table.0.alloc(span.clone()),
                Strategy::Recent(n) => table.recent(span, n),
                Strategy::Interned => *index
                    .entry(span)
                    .or_insert_with(|| table.0.alloc(span.clone())),
            })
            .collect::<Vec<_>>();
        bytes += table.0.len() * size_of::<Span>() + ids.len() * size_of::<Idx<Span>>();
        for id in black_box(ids) {
            let span = &table[id];
            checksum += span.start + span.end;
        }
    }
    (bytes, checksum)
}

#[test]
#[ignore = "timing comparison, run in release mode"]
fn source_site_cost() {
    let (bodies, stored) = corpus();
    println!(
        "{stored} ranges, {} bytes with table headers, instruction {}, block {}",
        stored * size_of::<Span>() + bodies.len() * size_of::<Sites>(),
        size_of::<Instruction>(),
        size_of::<Block>()
    );
    let n: usize = bodies.iter().map(Vec::len).sum();
    let expected: usize = bodies.iter().flatten().map(|s| s.start + s.end).sum();
    println!(
        "{} bodies, {n} sites, {} inline bytes, instruction {} vs {}, block {} vs {}",
        bodies.len(),
        n * size_of::<Span>(),
        size_of::<(LocalId, Op, Span)>(),
        size_of::<(LocalId, Op, Idx<Span>)>(),
        size_of::<(Vec<Instruction>, Exit, Span)>(),
        size_of::<(Vec<Instruction>, Exit, Idx<Span>)>()
    );
    let modes = [
        Strategy::Dense,
        Strategy::Recent(1),
        Strategy::Recent(4),
        Strategy::Recent(8),
        Strategy::Interned,
    ];
    let mut timings = modes.map(|_| Vec::new());
    let mut sizes = modes.map(|_| 0);
    for run in 0..25 {
        for j in 0..modes.len() {
            let i = (j + run) % modes.len();
            let start = Instant::now();
            let (bytes, checksum) = measure(black_box(&bodies), modes[i]);
            timings[i].push(start.elapsed().as_micros());
            assert_eq!(checksum, expected);
            sizes[i] = bytes;
        }
    }
    println!(
        "bytes {sizes:?} median us {:?}",
        timings.map(|mut times| {
            times.sort();
            times[12]
        })
    );
}
