use std::{fs, process::Command};

#[test]
fn imported_launch_survives_map_err_propagation_and_moves() {
    imported(
        r#"
pub enum Launch { Start(usize), Wait, Done }
pub enum GraphError { Cycle }

pub fn claim(choice: usize) -> Result<Launch, GraphError> {
    if choice == 0 { return Ok(Launch.Start(42)); }
    if choice == 1 { return Ok(Launch.Wait); }
    if choice == 2 { return Ok(Launch.Done); }
    Err(GraphError.Cycle)
}
"#,
        r#"
mod graph;
use crate::graph::{Launch, GraphError, claim};

enum Problem { Graph(GraphError) }

fn relay(result: Result<Launch, GraphError>) -> Result<Launch, Problem> {
    let next = (move result).mapErr(Problem.Graph)?;
    Ok(move next)
}

fn code(result: Result<Launch, GraphError>) -> usize {
    let Ok(next) = relay(move result) else { return 9; };
    match move next {
        Launch.Start(index) => index,
        Launch.Wait => 1,
        Launch.Done => 2,
    }
}

fn main() -> Int {
    let result = claim(0);
    let started = match &result {
        Ok(next) => match &next {
            Launch.Start(index) => index == 42,
            Launch.Wait => false,
            Launch.Done => false,
        },
        Err(_) => false,
    };
    if !started { return 1; }
    if code(move result) != 42 { return 2; }
    if code(claim(1)) != 1 { return 3; }
    if code(claim(2)) != 2 { return 4; }
    if code(claim(3)) != 9 { return 5; }
    match relay(claim(3)) {
        Err(Problem.Graph(problem)) => match move problem { GraphError.Cycle => 0, },
        Ok(_) => 6,
    }
}
"#,
    );
}

#[test]
fn imported_step_preserves_the_record_and_distinguishes_end_from_error() {
    imported(
        r#"
pub struct Issue { pub id: usize, pub titleLen: usize, pub open: Bool, pub next: usize }
pub enum Step { Record(Issue), End }
pub enum DecodeError { Invalid }

pub fn decode(choice: usize) -> Result<Step, DecodeError> {
    if choice == 0 {
        let issue = Issue { id: 41, titleLen: 7, open: true, next: 83 };
        return Ok(Step.Record(move issue));
    }
    if choice == 1 { return Ok(Step.End); }
    Err(DecodeError.Invalid)
}
"#,
        r#"
mod graph;
use crate::graph::{Step, Issue, DecodeError, decode};

enum Problem { Decode(DecodeError) }

fn relay(result: Result<Step, DecodeError>) -> Result<Step, Problem> {
    let step = (move result).mapErr(Problem.Decode)?;
    Ok(move step)
}

fn valid(issue: Issue) -> Bool {
    issue.id == 41 && issue.titleLen == 7 && issue.open && issue.next == 83
}

fn main() -> Int {
    let result = decode(0);
    let inspected = match &result {
        Ok(step) => match &step {
            Step.Record(issue) => issue.id == 41 && issue.titleLen == 7 && issue.open && issue.next == 83,
            Step.End => false,
        },
        Err(_) => false,
    };
    if !inspected { return 1; }
    let Ok(step) = relay(move result) else { return 2; };
    let moved = match move step {
        Step.Record(issue) => valid(move issue),
        Step.End => false,
    };
    if !moved { return 3; }
    let Ok(end) = relay(decode(1)) else { return 4; };
    let done = match move end {
        Step.Record(_) => false,
        Step.End => true,
    };
    if !done { return 5; }
    match relay(decode(2)) {
        Err(Problem.Decode(error)) => match move error { DecodeError.Invalid => 0, },
        Ok(_) => 6,
    }
}
"#,
    );
}

fn imported(graph: &str, main: &str) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("alunan.toml"),
        "[package]\nname='launch'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::write(root.join("src/graph.alu"), graph).unwrap();
    fs::write(root.join("src/main.alu"), main).unwrap();
    let alunan = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
    };
    alunan(&["check"]);
    alunan(&["run"]);
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        alunan(&["build", "-o", "native"]);
        let out = Command::new(root.join("native")).output().unwrap();
        assert!(out.status.success(), "{out:?}");
    }
}
