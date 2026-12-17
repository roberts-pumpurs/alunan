use std::{fs, path::Path, process::Command};

fn check(path: &Path, sites: bool) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_alunan"));
    cmd.arg("check");
    if sites {
        cmd.arg("--suspension-sites");
    }
    cmd.arg(path).output().unwrap()
}

fn calls(path: &Path) -> Vec<[usize; 4]> {
    #[derive(serde::Deserialize)]
    struct Report {
        version: u32,
        calls: Vec<[usize; 4]>,
    }
    let output = check(path, true);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.version, 1);
    report.calls
}

#[test]
fn suspension_sites_use_the_bound_callback_and_original_file_bytes() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("reader.alu"),
        "pub fn pause() -> Unit needs Suspend {}\nfn other() -> Unit needs Suspend { pause(); }",
    )
    .unwrap();
    let path = dir.path().join("main.alu");
    let source = r#"use std::io::*;
mod reader;
fn visit<E>(cb: fn() needs E) -> Unit needs E { cb()?; }
fn empty() -> Unit {}
fn blocking() -> Unit needs Stdout, Stall { discard Stdout.line(b"now"); }
fn test() -> Unit needs Stdout, Stall, Suspend {
    let text = "é"; visit(empty); visit(blocking); visit(reader::pause);
    blocking(); empty(); reader::pause();
    discard Stdout.writeWhenReady(b"ready");
    visit(
        reader::pause
    );
}
"#;
    fs::write(&path, source).unwrap();
    let plain = check(&path, false);
    assert!(plain.status.success() && plain.stdout.is_empty());
    assert_eq!(
        calls(&path),
        [
            [7, 53, 7, 73],
            [8, 26, 8, 41],
            [9, 13, 9, 44],
            [10, 5, 12, 6]
        ]
    );
}

#[test]
fn suspension_sites_preserve_handler_and_trait_promises() {
    assert_eq!(
        calls(Path::new("tests/programs/suspension.alu")),
        [[12, 5, 12, 12], [17, 9, 17, 17], [22, 12, 22, 24]]
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.alu");
    fs::write(
        &path,
        "trait Report { fn send(&self) -> Unit needs Suspend; }
struct Quiet { ready: Bool }
impl Report for Quiet { fn send(&self) -> Unit {} }
fn report() -> Unit needs Suspend {
    let r = Quiet { ready: false };
    r.send();
}",
    )
    .unwrap();
    assert_eq!(calls(&path), [[6, 5, 6, 13]]);
}

#[test]
fn suspension_sites_follow_the_handler_bound_to_a_callback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("callback.alu");
    let source =
        include_str!("programs/callback.alu").replace("needs Stdout {", "needs Stdout, Suspend {");
    fs::write(&path, source).unwrap();
    assert_eq!(calls(&path), [[33, 12, 33, 35], [34, 12, 34, 31]]);
}

#[test]
fn suspension_sites_never_publish_partial_results_or_change_errors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hidden.alu");
    fs::write(
        &path,
        "fn apply<E>(cb: fn() needs E) -> Unit needs E { cb()?; }
fn wait() -> Unit needs Suspend {}
fn allowed() -> Unit needs Suspend { wait(); }
fn hidden() -> Unit { apply(wait); }",
    )
    .unwrap();
    let plain = check(&path, false);
    assert_eq!(plain.status.code(), Some(2));
    assert!(plain.stdout.is_empty());
    let error = String::from_utf8_lossy(&plain.stderr);
    assert!(
        error.contains("wait requires Suspend")
            && error.contains("hidden does not declare Suspend"),
        "{error}"
    );
    assert_eq!(check(&path, true), plain);
}
