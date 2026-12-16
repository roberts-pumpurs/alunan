use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}
fn command(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> Output {
    let out = command(dir, args);
    assert!(
        out.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}
fn err(dir: &Path, args: &[&str], reason: &str) {
    let out = command(dir, args);
    let error = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{args:?}: {error}");
    assert!(error.contains(reason), "{args:?}: {error}");
}
fn manifest(name: &str) -> String {
    format!("[package]\nname='{name}'\nversion='1.0.0'\n")
}
fn setup() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "alunan.toml", "[workspace]\nmembers=['app','shared']");
    write(dir, "shared/alunan.toml", &manifest("shared"));
    write(
        dir,
        "app/alunan.toml",
        &(manifest("app") + "[dependencies]\napi={path='../shared',package='shared'}"),
    );
    write(
        dir,
        "shared/src/lib.alu",
        "mod inner; pub use crate::inner::{value, Boxed};",
    );
    write(
        dir,
        "shared/src/inner.alu",
        "pub struct Boxed { n: usize } pub fn value() -> Bool { true }",
    );
    write(
        dir,
        "app/src/main.alu",
        "use api::value as ready; fn main() -> Int { if ready() { return 0; } 1 }",
    );
    tmp
}
#[test]
fn packages_follow_reexports_private_fields_and_edited_dependencies() {
    let tmp = setup();
    let dir = tmp.path();
    err(dir, &["check", "--locked"], "stale");
    ok(dir, &["check", "--workspace"]);
    ok(dir, &["run", "-p", "app", "--locked"]);
    ok(&dir.join("app/src"), &["check", "--locked"]);
    assert!(
        !fs::read_to_string(dir.join("alunan.lock"))
            .unwrap()
            .contains(dir.to_str().unwrap())
    );
    write(
        dir,
        "shared/src/inner.alu",
        "pub struct Boxed { n: usize } pub fn value() -> Bool { false }",
    );
    assert_eq!(
        command(dir, &["run", "-p", "app", "--locked"])
            .status
            .code(),
        Some(1)
    );
    write(
        dir,
        "app/src/main.alu",
        "use api::Boxed; fn main() -> Unit { let x = Boxed { n: 1 }; }",
    );
    for action in ["check", "build", "run"] {
        err(dir, &[action, "-p", "app"], "private");
    }
    write(dir, "app/src/main.alu", "fn main() -> Unit {}");
    write(dir, "shared/src/inner/mod.alu", "fn wrong() -> Unit {}");
    err(dir, &["check"], "inner/mod.alu");
    fs::remove_file(dir.join("shared/src/inner.alu")).unwrap();
    err(dir, &["check"], "value");
}
#[test]
fn package_resolution_checks_cycles_duplicate_roots_and_unreachable_modules() {
    let tmp = setup();
    let dir = tmp.path();
    write(dir, "app/src/bin/app.alu", "fn main() -> Unit {}");
    err(dir, &["check"], "duplicate binary");
    fs::remove_file(dir.join("app/src/bin/app.alu")).unwrap();
    write(
        dir,
        "app/src/main.alu",
        "mod extra { fn wrong() -> Bool { b\"\" } } fn main() -> Unit {}",
    );
    err(dir, &["check"], "Bool");
    ok(dir, &["check", "-p", "shared"]);
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared") + "[dependencies]\napp={path='../app'}"),
    );
    err(dir, &["check"], "dependency cycle");
}
#[test]
fn package_globs_resolve_conflicts_and_empty_program_needs_no_io() {
    let tmp = setup();
    let dir = tmp.path();
    let modules =
        "mod a { pub fn f() -> Unit {} } mod b { pub fn f() -> Unit {} } use a::*; use b::*;";
    write(
        dir,
        "app/src/main.alu",
        &format!("{modules} fn main() -> Unit {{ f(); }}"),
    );
    err(dir, &["check"], "ambiguous f");
    write(
        dir,
        "app/src/main.alu",
        &format!("{modules} use a::f; fn main() -> Unit {{ f(); }}"),
    );
    ok(dir, &["run", "-p", "app"]);
    write(
        dir,
        "app/src/main.alu",
        "fn main() -> Unit needs Stdout { discard Stdout.line(b\"x\"); }",
    );
    err(dir, &["check"], "explicit use");
    write(
        dir,
        "app/src/main.alu",
        "use std::io::Stdout; fn main() -> Unit {}",
    );
    ok(
        dir,
        &["build", "-p", "app", "--bin", "app", "-o", "command"],
    );
    let nm = Command::new("nm")
        .arg("-u")
        .arg(dir.join("command"))
        .output()
        .unwrap();
    assert!(nm.status.success());
    let symbols = String::from_utf8_lossy(&nm.stdout);
    for sym in ["_read", "_write", "_malloc", "_signal"] {
        assert!(!symbols.contains(sym), "{symbols}");
    }
}
