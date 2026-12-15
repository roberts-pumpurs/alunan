#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn isolated(binary: &Path, home: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .current_dir(home)
        .env_clear()
        .env("PATH", "/nonexistent")
        .env("HOME", home);
    command
}

fn verify(mut command: Command) {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"tree\nbark\0\nark")
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"bark\0\nark\n");
    assert!(result.stderr.is_empty());
}

#[test]
fn copied_compiler_checks_and_runs_without_tools_and_explains_a_missing_sdk() {
    let work = tempfile::tempdir().unwrap();
    let root = work.path();
    let binary = root.join("installed alunan");
    fs::copy(env!("CARGO_BIN_EXE_alunan"), &binary).unwrap();
    fs::write(
        root.join("pilot.alu"),
        include_bytes!("../examples/grep.alu"),
    )
    .unwrap();
    let check = isolated(&binary, root)
        .args(["check", "pilot.alu"])
        .output()
        .unwrap();
    assert!(check.status.success(), "{check:?}");
    let mut run = isolated(&binary, root);
    run.args(["run", "pilot.alu", "ark"]);
    verify(run);
    let build = isolated(&binary, root)
        .args(["build", "pilot.alu", "-o", "native"])
        .output()
        .unwrap();
    assert_eq!(build.status.code(), Some(2));
    assert!(
        String::from_utf8(build.stderr)
            .unwrap()
            .contains("xcode-select --install")
    );
    assert!(!root.join("native").exists());
    let build = isolated(&binary, root)
        .env("PATH", "/usr/bin:/bin")
        .args(["build", "pilot.alu", "-o", "native", "--trace"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let trace = String::from_utf8(build.stderr).unwrap();
    assert!(
        trace.contains("Apple clang version") && trace.contains("macOS SDK"),
        "{trace}"
    );
    let standalone = tempfile::tempdir().unwrap();
    let native = standalone.path().join("grep");
    fs::copy(root.join("native"), &native).unwrap();
    work.close().unwrap();
    let mut command = isolated(&native, standalone.path());
    command.arg("ark");
    verify(command);
    let libraries = Command::new("xcrun")
        .args(["otool", "-L"])
        .arg(native)
        .output()
        .unwrap();
    assert!(libraries.status.success());
    let dependencies = String::from_utf8(libraries.stdout).unwrap();
    let libs = dependencies
        .lines()
        .skip(1)
        .map(|s| s.split_whitespace().next().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(libs, ["/usr/lib/libSystem.B.dylib"]);
}
