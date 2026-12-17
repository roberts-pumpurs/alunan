use super::{command, manifest, ok, setup, write};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Report {
    version: u8,
    #[serde(flatten)]
    answer: Answer,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer {
    Definition(Option<Definition>),
    Exports(Vec<String>),
}

#[derive(Deserialize)]
struct Definition {
    path: PathBuf,
    start: usize,
    end: usize,
    sha256: String,
}

fn query(dir: &Path, file: &Path, op: &str, arg: &str) -> Answer {
    let output = ok(
        dir,
        &["editor", "--locked", op, file.to_str().unwrap(), arg],
    );
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.version, 1);
    report.answer
}

fn definition(dir: &Path, file: &Path, needle: &str) -> Option<Definition> {
    let byte = fs::read_to_string(file).unwrap().find(needle).unwrap() + 1;
    let Answer::Definition(target) = query(dir, file, "definition", &byte.to_string()) else {
        panic!()
    };
    target
}

fn assert_target(target: Definition, file: &Path, name: &str) {
    let source = fs::read_to_string(file).unwrap();
    assert_eq!(target.path, file.canonicalize().unwrap());
    assert_eq!(
        target.start,
        source.find(&format!("fn {name}(")).unwrap() + 3
    );
    assert_eq!(target.end, target.start + name.len());
    assert_eq!(
        target.sha256,
        Sha256::digest(source)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
}

fn exports(dir: &Path, file: &Path, path: &str) -> Vec<String> {
    let Answer::Exports(names) = query(dir, file, "exports", path) else {
        panic!()
    };
    names
}

#[test]
fn editor_resolves_saved_calls_across_path_dependencies() {
    for (dir, file, name, target) in [
        (
            "examples/search",
            "src/flags.alu",
            "supportedGlob",
            "../search-filters/src/glob.alu",
        ),
        (
            "examples/issue-api/tests/caller",
            "src/lib.alu",
            "decode",
            "../../src/routes.alu",
        ),
    ] {
        let dir = Path::new(dir).canonicalize().unwrap();
        let file = dir.join(file);
        assert_target(
            definition(&dir, &file, &format!("{name}(")).unwrap(),
            &dir.join(target),
            name,
        );
    }
}

#[test]
fn editor_follows_aliases_and_ignores_shadowing_and_text() {
    let tmp = setup();
    let dir = tmp.path().canonicalize().unwrap();
    let app = dir.join("app");
    let file = app.join("src/main.alu");
    write(
        &dir,
        "shared/src/lib.alu",
        "mod inner; pub use crate::inner::value as published;",
    );
    write(
        &dir,
        "shared/src/inner.alu",
        "// café\r\npub fn value() -> Bool { true }\r\n",
    );
    write(
        &app,
        "src/main.alu",
        "use api::published as ready;
// café ready() here
fn shadow(ready: fn() -> Bool) -> Bool { ready() }
fn main() -> Int { if ready() { return 0; } 1 }",
    );
    ok(&app, &["check"]);
    assert_target(
        definition(&app, &file, "ready() {").unwrap(),
        &dir.join("shared/src/inner.alu"),
        "value",
    );
    assert!(definition(&app, &file, "ready() }").is_none());
    assert!(definition(&app, &file, "ready() here").is_none());
    assert_eq!(exports(&app, &file, "api"), ["published"]);
}

#[test]
fn editor_lists_only_public_unambiguous_names_in_the_selected_module() {
    let tmp = setup();
    let dir = tmp.path().canonicalize().unwrap();
    let app = dir.join("app");
    let file = app.join("src/main.alu");
    write(
        &app,
        "src/main.alu",
        "mod routes {
    mod a { pub fn hidden() -> Bool { true } pub fn same() -> Bool { true } }
    mod b { pub fn same() -> Bool { false } pub fn visible() -> Bool { true } }
    pub use self::a::*;
    pub use self::b::*;
    pub use self::a::hidden as renamed;
    fn hidden() -> Bool { false }
    pub(crate) fn restricted() -> Bool { false }
    pub struct Data { pub x: Bool }
}
fn main() -> Int { if routes::visible() { return 0; } 1 }",
    );
    ok(&app, &["check"]);
    assert_target(
        definition(&app, &file, "visible() { return").unwrap(),
        &file,
        "visible",
    );
    assert!(definition(&app, &file, "routes::visible").is_none());
    assert_eq!(
        exports(&app, &file, "crate::routes"),
        ["Data", "renamed", "visible"]
    );
}

#[test]
fn editor_rejects_unlocked_invalid_and_unchecked_requests_without_a_reply() {
    let tmp = setup();
    let dir = tmp.path().canonicalize().unwrap();
    let app = dir.join("app");
    let file = app.join("src/main.alu");
    let reject = |args: &[&str]| {
        let result = command(&app, args);
        assert!(!result.status.success(), "{args:?}");
        assert!(result.stdout.is_empty());
    };
    let path = file.to_str().unwrap();
    let args = ["editor", "--locked", "exports", path, "api"];
    reject(&args);
    assert!(!dir.join("alunan.lock").exists());
    ok(&app, &["check"]);
    reject(&["editor", "exports", path, "api"]);
    reject(&["editor", "--locked", "definition", "src/main.alu", "1"]);
    reject(&["editor", "--locked", "definition", path, "99999"]);
    reject(&["editor", "--locked", "exports", path, "api::inner"]);
    reject(&["editor", "--locked", "exports", path, "api::"]);
    reject(&[
        "editor",
        "--locked",
        "exports",
        dir.join("shared/src/lib.alu").to_str().unwrap(),
        "crate",
    ]);
    let lock = dir.join("alunan.lock");
    let stale = fs::read_to_string(&lock).unwrap().replace("1.0.0", "1.2.3");
    fs::write(&lock, &stale).unwrap();
    reject(&args);
    assert_eq!(fs::read_to_string(&lock).unwrap(), stale);
    ok(&app, &["check"]);
    write(&app, "src/main.alu", "fn main() -> Int { true }");
    reject(&args);
}

#[test]
fn editor_requires_the_packages_proof_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let file = dir.join("src/main.alu");
    write(&dir, "alunan.toml", &manifest("app"));
    write(
        &dir,
        "src/main.alu",
        "fn value() -> Int { 42 } fn main() -> Int { value() }",
    );
    ok(&dir, &["check"]);
    write(
        &dir,
        "alunan.toml",
        &(manifest("app")
            + "
[verify.answer]
kind='lean'
root='app::value'
project='verify'
spec='Spec.answer'
proof='Proof.answer'"),
    );
    let out = command(
        &dir,
        &[
            "editor",
            "--locked",
            "exports",
            file.to_str().unwrap(),
            "crate",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("verification lock"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
