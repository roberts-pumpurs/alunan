use std::{fs, process::Command};

#[test]
fn imported_launch_survives_map_err_propagation_and_moves() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("alunan.toml"),
        "[package]\nname='launch'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::write(
        root.join("src/graph.alu"),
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
    )
    .unwrap();
    fs::write(
        root.join("src/main.alu"),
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
    )
    .unwrap();
    let alunan = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
    };
    alunan(&["run"]);
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        alunan(&["build", "-o", "native"]);
        let out = Command::new(root.join("native")).output().unwrap();
        assert!(out.status.success(), "{out:?}");
    }
}
