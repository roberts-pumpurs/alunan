use std::{fs, path::Path, process::Command};

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn package(dir: &Path) {
    for file in ["alunan.toml", "src/lib.alu", "tests/range.alu"] {
        let source = fs::read_to_string(Path::new("tests/test_command").join(file)).unwrap();
        write(dir, file, &source);
    }
}

fn alunan(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alunan"));
    command
        .current_dir(dir)
        .env("HOME", dir)
        .env_remove("ALUNAN_VERIFY_TRUST");
    command
}

fn run(command: &mut Command, status: i32) -> (String, String) {
    let output = command.output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        output.status.code(),
        Some(status),
        "{command:?}\n{stdout}{stderr}"
    );
    (stdout, stderr)
}

fn blocked(dir: &Path, args: &[&str], reason: &str) {
    let (stdout, stderr) = run(alunan(dir).arg("test").args(args), 2);
    assert!(stdout.is_empty(), "{stdout}");
    assert!(stderr.contains(reason), "{stderr}");
}

#[test]
fn failure_reports_the_original_expression_and_continues_with_the_next_suite() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    package(dir);
    write(
        dir,
        "tests/failure.alu",
        include_str!("test_command/tests/failure.alu"),
    );

    let (out, err) = run(alunan(dir).arg("test"), 1);
    assert_eq!(
        out,
        "FAILED bounds::failure::testPastEnd\nok bounds::range::testEmpty\nok bounds::range::testLast\n"
    );
    assert!(err.contains("tests/failure.alu:4:5"), "{err}");
    assert!(err.contains("inside(3, 3)"), "{err}");
    assert!(!err.contains("zzAlu"), "{err}");

    let (out, err) = run(
        alunan(dir).args(["test", "--locked", "--filter", "range::testL"]),
        0,
    );
    assert_eq!(out, "ok bounds::range::testLast\n");
    assert!(err.is_empty(), "{err}");
    blocked(dir, &["--filter", "absent"], "no tests match");
}

#[test]
fn workspace_and_package_selection_only_run_root_assertions() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "alunan.toml",
        "[workspace]\nmembers=['client','bounds']",
    );
    package(&dir.join("bounds"));
    write(
        dir,
        "client/alunan.toml",
        "[package]\nname='client'\nversion='1.0.0'\n[dependencies]\nbounds={path='../bounds'}",
    );
    write(
        dir,
        "client/src/lib.alu",
        "pub fn testLibrary() -> Bool { false }",
    );
    write(dir, "client/src/main.alu", "fn main() -> Unit {}");
    write(
        dir,
        "client/tests/range.alu",
        "mod inner { pub fn testNested() -> Bool { false } }
         fn testhelper() -> Bool { bounds::contains(1, 2) }
         fn testLast() -> Bool { testhelper() }",
    );
    let (all, _) = run(alunan(dir).args(["test", "--workspace"]), 0);
    assert_eq!(
        all,
        "ok bounds::range::testEmpty\nok bounds::range::testLast\nok client::range::testLast\n"
    );
    let (selected, _) = run(alunan(dir).args(["test", "-p", "client", "--locked"]), 0);
    assert_eq!(selected, "ok client::range::testLast\n");
    let (member, _) = run(
        alunan(&dir.join("client/src")).args(["test", "--locked"]),
        0,
    );
    assert_eq!(member, selected);
    let (filtered, _) = run(
        alunan(dir).args(["test", "--workspace", "--filter", "client::range"]),
        0,
    );
    assert_eq!(filtered, selected);
}

#[test]
fn missing_suites_and_redirected_test_sources_are_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    package(dir);
    fs::rename(dir.join("tests"), dir.join("other")).unwrap();
    blocked(dir, &[], "no tests found");
    std::os::unix::fs::symlink("other", dir.join("tests")).unwrap();
    blocked(dir, &[], "symlink");
    fs::remove_file(dir.join("tests")).unwrap();
    fs::create_dir(dir.join("tests")).unwrap();
    std::os::unix::fs::symlink("../other/range.alu", dir.join("tests/range.alu")).unwrap();
    blocked(dir, &[], "symlink");
}

#[test]
fn filtered_out_suites_must_compile_and_declare_valid_assertions_before_any_run() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    package(dir);
    let signature = "expected fn testWrong() -> Bool";
    for (source, reason) in [
        ("fn testWrong(x: Bool) -> Bool { x }", signature),
        ("fn testWrong(cb: fn() -> Bool) -> Bool { cb() }", signature),
        ("fn testWrong() -> Int { 1 }", signature),
        ("fn testWrong() -> Bool needs Stall { true }", signature),
        (
            "fn testWrong() -> Bool { if false { abort(); } true }",
            "requires Abort",
        ),
        ("fn testOther() -> Bool { @ }", "unsupported character"),
        (
            "fn unused() -> Bool { missing() } fn testOther() -> Bool { true }",
            "missing",
        ),
        ("fn helper() -> Bool { true }", "no tests found"),
        (
            "fn main() -> Unit {} fn testOther() -> Bool { true }",
            "cannot declare main",
        ),
        (
            r#"use std::io::Stdout;
            fn testOther() -> Bool { discard Stdout.line(b"unexpected"); true }"#,
            "requires Stdout",
        ),
    ] {
        write(dir, "tests/second.alu", source);
        blocked(dir, &["--filter", "testLast"], reason);
    }
}

#[test]
fn ordinary_array_and_loop_tests_report_only_the_return_taken() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    package(dir);
    write(
        dir,
        "tests/range.alu",
        "fn testArray() -> Bool { let mut buf = [0u8; 1]; buf[0] == 0u8 }
         fn testBranch() -> Bool {
             let mut i = 0;
             while i < 8192 { i += 1; }
             if i == 8192 { return i == 0; }
             true
         }
         fn testNext() -> Bool { true }",
    );
    let (out, err) = run(alunan(dir).arg("test"), 1);
    assert_eq!(
        out,
        "ok bounds::range::testArray\nFAILED bounds::range::testBranch\nok bounds::range::testNext\n"
    );
    assert!(
        err.contains("range.alu:5:") && err.contains("return i == 0"),
        "{err}"
    );
    assert!(!err.contains("possible return"), "{err}");
}

#[test]
fn locked_tests_leave_a_stale_lock_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    package(dir);
    run(alunan(dir).arg("check"), 0);
    let lock = dir.join("alunan.lock");
    let original = fs::read(&lock).unwrap();
    write(
        dir,
        "alunan.toml",
        "[package]\nname='bounds'\nversion='2.0.0'",
    );
    blocked(dir, &["--locked"], "stale");
    assert_eq!(fs::read(lock).unwrap(), original);
}

fn with_required_proof(dir: &Path) {
    package(dir);
    write(
        dir,
        "alunan.toml",
        &format!(
            "{}
[verify.version]
kind = 'lean'
root = 'range::validVersion'
project = 'verify'
spec = 'Specification.rejectLongVersion'
proof = 'Version.rejectLongVersion'",
            include_str!("test_command/alunan.toml")
        ),
    );
    // The production binary shares the suite name and accepts four bytes.
    // The WebSocket proof requires rejection at that length.
    write(
        dir,
        "src/bin/range.alu",
        "fn validVersion(value: Bytes) -> Bool { value.len() <= 4 }
         fn main() -> Unit {}",
    );
}

#[test]
fn missing_required_proof_lock_blocks_tests() {
    let tmp = tempfile::tempdir().unwrap();
    with_required_proof(tmp.path());
    blocked(tmp.path(), &[], "verification lock");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires the pinned Lean 4.36.0 toolchain"]
fn open_required_proof_blocks_even_a_passing_filtered_assertion() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    with_required_proof(dir);
    for file in [
        "lakefile.toml",
        "lake-manifest.json",
        "lean-toolchain",
        "Specification.lean",
        "Version.lean",
    ] {
        let path = Path::new("examples/websocket/verify").join(file);
        write(
            dir,
            &format!("verify/{file}"),
            &fs::read_to_string(path).unwrap(),
        );
    }
    let elan = std::env::var_os("ELAN_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::home_dir().unwrap().join(".elan"));
    let (lock, _) = run(
        alunan(dir).env("ELAN_HOME", &elan).args(["verify", "lock"]),
        0,
    );
    let trust = lock.strip_prefix("bounds version ").unwrap().trim();
    let (out, err) = run(
        alunan(dir)
            .env("ELAN_HOME", elan)
            .env("ALUNAN_VERIFY_TRUST", trust)
            .args(["test", "--locked", "--filter", "testLast"]),
        1,
    );
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("bounds::version open"), "{err}");
}
