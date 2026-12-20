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
fn installed_compiler_uses_its_own_tools_and_only_needs_the_sdk_for_builds() {
    let work = tempfile::tempdir().unwrap();
    let root = work.path();
    let install = root.join("installed prefix");
    let tools = install.join("libexec/alunan");
    fs::create_dir_all(&tools).unwrap();
    fs::create_dir(install.join("bin")).unwrap();
    let binary = install.join("bin/alunan");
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
    for tool in ["alunan-opt", "mlir-translate", "llvm-link", "opt", "llc"] {
        let path = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join(tool))
            .find(|path| path.is_file())
            .unwrap_or_else(|| panic!("missing {tool} in PATH"));
        std::os::unix::fs::symlink(path.canonicalize().unwrap(), tools.join(tool)).unwrap();
    }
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
        trace.contains("libexec/alunan/alunan-opt") && trace.contains("macOS SDK"),
        "{trace}"
    );
    // A native run must fail on an incomplete bundle even with LLVM on PATH.
    fs::remove_file(tools.join("mlir-translate")).unwrap();
    fs::write(
        root.join("threads.alu"),
        "use std::thread::Threads; fn main() -> Unit needs Threads { discard Threads.count(); }",
    )
    .unwrap();
    let run = Command::new(&binary)
        .current_dir(root)
        .args(["run", "threads.alu"])
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2), "{run:?}");
    assert!(
        String::from_utf8_lossy(&run.stderr).contains("libexec/alunan/mlir-translate"),
        "{run:?}"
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
