use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn doc(dir: &Path, args: &[&str]) -> Output {
    let home = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", "")
        .arg("doc")
        .args(args)
        .output()
        .unwrap()
}

fn read(dir: &Path, item: &str) -> String {
    let output = doc(dir, &[item]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn find_filesystem_effects_without_a_checkout_or_tools() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    assert!(read(dir, "--help").contains("std::fs"));
    assert!(read(dir, "std").contains("std::fs"));
    let fs = read(dir, "std::fs");
    assert!(fs.contains("std::fs::walk"));
    assert!(fs.contains("std::fs::readInto"));
    let walk = read(dir, "std::fs::walk::walkTree");
    assert!(walk.contains("visit: fn(Bytes, EntryKind) -> Bool needs E"));
    assert!(walk.contains("Result<Bool, ListError> needs FsList, FsInspect, FsOpenRead, Stall, E"));
    let read_into = read(dir, "std::fs::readInto");
    assert!(read_into.contains("file: &mut ReadFile<S>, dest: &mut [u8]"));
    assert!(
        read_into.contains("Result<{ n: usize | n <= dest.len() }, ReadError> needs FsRead<S>")
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn reject_invalid_doc_requests_without_partial_output() {
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        &[][..],
        &["--locked"],
        &["std::fs", "--locked"],
        &["--locked", "pkg", "--target", "native"],
        &["std::fs::walkTree"],
        &["std::fs::"],
    ] {
        let out = doc(tmp.path(), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert!(!out.stderr.is_empty(), "{args:?}");
    }
}

#[test]
fn refuse_packages_that_need_external_tools() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/lib.alu"), "pub fn value() -> Bool { true }").unwrap();
    let manifest = "[package]\nname='sample'\nversion='1.0.0'\n";
    for (extra, reason) in [
        ("[rust.dependencies]\nregex='1'", "Cargo"),
        (
            "[verify.claim]\nkind='lean'\nroot='lib::value'\nproject='verify'\nspec='Spec.answer'\nproof='Proof.answer'",
            "proof",
        ),
    ] {
        fs::write(dir.join("alunan.toml"), format!("{manifest}{extra}")).unwrap();
        let out = doc(dir, &["--locked", "sample"]);
        let error = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(error.contains(reason), "{error}");
        assert!(!dir.join("alunan.lock").exists());
    }
}

#[test]
fn keep_the_borrow_sources_and_public_spelling_in_search() {
    let output = doc(Path::new("examples/search"), &["--locked", "search"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let api = String::from_utf8(output.stdout).unwrap();
    assert!(api.contains("search::assemble"));
    assert!(api.contains("from { part, pending } needs Alloc<A>, Free<A>"));
    assert!(api.contains("search::scanStatus"));
    assert!(!api.contains("search::status"));
}

#[test]
fn withhold_library_declarations_when_the_binary_fails_checking() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(
        dir.join("alunan.toml"),
        "[package]\nname='sample'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.alu"), "pub fn value() -> Int { 42 }").unwrap();
    let main = dir.join("src/main.alu");
    fs::write(&main, "fn main() -> Int { 0 }").unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_alunan"))
            .current_dir(dir)
            .env("HOME", dir)
            .arg("check")
            .status()
            .unwrap()
            .success()
    );
    let args = ["--locked", "sample"];
    assert!(doc(dir, &args).status.success());
    fs::write(&main, "fn main() -> Int { true }").unwrap();
    let out = doc(dir, &args);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("main.alu"));
}
