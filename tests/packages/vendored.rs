use super::{err, fs, manifest, ok, write};
use std::os::unix::fs::symlink;

const EDGES: &str = "[dependencies]
old = { package = 'codec', path = 'vendor/v1', vendored = true }
current = { package = 'codec', path = 'vendor/v2', vendored = true }
";

fn checkout() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("app");
    write(&dir, "alunan.toml", &(manifest("app") + EDGES));
    write(
        &dir,
        "src/main.alu",
        "fn main() -> Int { if old::value() == 1 && current::value() == 2 { return 0; } 1 }",
    );
    write(&dir, "vendor/v1/alunan.toml", &manifest("codec"));
    write(&dir, "vendor/v1/src/lib.alu", "pub fn value() -> Int { 1 }");
    write(
        &dir,
        "vendor/v2/alunan.toml",
        &(manifest("codec").replace("1.0.0", "2.0.0")
            + "[dependencies]\nbase = { path = '../base' }"),
    );
    write(
        &dir,
        "vendor/v2/src/lib.alu",
        "pub fn value() -> Int { base::value() }",
    );
    write(&dir, "vendor/base/alunan.toml", &manifest("base"));
    write(
        &dir,
        "vendor/base/src/lib.alu",
        "mod inner; pub use crate::inner::value;",
    );
    write(
        &dir,
        "vendor/base/src/inner/mod.alu",
        "pub fn value() -> Int { 2 }",
    );
    tmp
}

#[test]
fn two_versions_keep_their_aliases_and_lock_after_a_move() {
    let tmp = checkout();
    let dir = tmp.path().join("app");
    ok(&dir, &["check"]);
    let lock = fs::read_to_string(dir.join("alunan.lock")).unwrap();
    assert_eq!(lock.matches("blake3 = ").count(), 3);
    assert!(!lock.contains(tmp.path().to_str().unwrap()));
    let moved = tmp.path().join("moved");
    fs::rename(&dir, &moved).unwrap();
    ok(&moved, &["build", "--locked", "-o", "program"]);
    ok(&moved, &["run", "--locked"]);
    fs::remove_file(moved.join("alunan.lock")).unwrap();
    ok(&moved, &["check"]);
    assert_eq!(fs::read_to_string(moved.join("alunan.lock")).unwrap(), lock);
}

#[test]
fn changed_bytes_never_refresh_a_vendored_pin() {
    let tmp = checkout();
    let dir = tmp.path().join("app");
    ok(&dir, &["check"]);
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    for file in [
        "vendor/v1/src/lib.alu",
        "vendor/v2/alunan.toml",
        "vendor/base/src/inner/mod.alu",
    ] {
        let saved = fs::read_to_string(dir.join(file)).unwrap();
        let changed = if file.ends_with(".toml") {
            format!("{saved}\n")
        } else {
            saved.replace(['1', '2'], "9")
        };
        write(&dir, file, &changed);
        for cmd in ["check", "build", "run"] {
            err(&dir, &[cmd, "--locked"], "vendored source changed");
            err(&dir, &[cmd], "vendored source changed");
        }
        assert_eq!(fs::read(dir.join("alunan.lock")).unwrap(), lock);
        write(&dir, file, &saved);
    }
    write(&dir, "vendor/v1/src/unused.alu", "");
    err(&dir, &["check"], "vendored source changed");
}

#[test]
fn redirects_cannot_substitute_a_directory_manifest_or_module() {
    let tmp = checkout();
    let dir = tmp.path().join("app");
    ok(&dir, &["check"]);
    for file in [
        "vendor/v1",
        "vendor/v2/alunan.toml",
        "vendor/base/src/inner",
        "vendor/base/src/inner/mod.alu",
    ] {
        let path = dir.join(file);
        let other = tmp.path().join("other");
        fs::rename(&path, &other).unwrap();
        symlink(&other, &path).unwrap();
        err(&dir, &["check", "--locked"], "symlink");
        fs::remove_file(&path).unwrap();
        fs::rename(&other, &path).unwrap();
    }
}

#[test]
fn one_directory_cannot_be_both_editable_and_vendored() {
    let tmp = checkout();
    let dir = tmp.path().join("app");
    for alias in ["aaa", "zzz"] {
        write(
            &dir,
            "alunan.toml",
            &format!(
                "{}{EDGES}{alias} = {{ package = 'base', path = 'vendor/base' }}",
                manifest("app")
            ),
        );
        err(&dir, &["check"], "both editable and vendored");
    }
}

#[test]
fn replacing_a_pin_requires_a_new_directory_and_lock() {
    let tmp = checkout();
    let dir = tmp.path().join("app");
    ok(&dir, &["check"]);
    write(
        &dir,
        "alunan.toml",
        &(manifest("app") + &EDGES.replace(", vendored = true", "")),
    );
    err(&dir, &["check"], "vendored source changed");
    fs::rename(dir.join("vendor/v1"), dir.join("vendor/replacement")).unwrap();
    write(
        &dir,
        "alunan.toml",
        &(manifest("app") + &EDGES.replace("vendor/v1", "vendor/replacement")),
    );
    err(&dir, &["check", "--locked"], "stale");
    ok(&dir, &["check"]);
    ok(&dir, &["check", "--locked"]);
}

#[test]
fn vendored_dependencies_stay_in_the_checkout_and_cannot_start_cargo() {
    let tmp = checkout();
    let dir = tmp.path().join("app");
    for path in ["../../../outside", "/outside"] {
        write(
            &dir,
            "vendor/v2/alunan.toml",
            &format!(
                "{}[dependencies]\nbase = {{ path = '{path}' }}",
                manifest("codec")
            ),
        );
        err(&dir, &["check"], "must be relative and stay inside");
    }
    write(
        &dir,
        "vendor/v2/alunan.toml",
        &(manifest("codec") + "[rust.dependencies]\nexternal = '1'"),
    );
    err(
        &dir,
        &["check"],
        "vendored Alunan packages cannot declare Rust",
    );
    assert!(!dir.join("alunan.lock").exists());
}

#[test]
fn matching_digests_do_not_merge_library_identities() {
    let tmp = checkout();
    let dir = tmp.path().join("app");
    let app = manifest("app") + &EDGES.replace("vendor/v2", "./vendor/v1");
    write(&dir, "alunan.toml", &app);
    write(
        &dir,
        "src/main.alu",
        "fn main() -> Int { current::read(old::make()) }",
    );
    for version in ["v1", "v2"] {
        let codec = dir.join("vendor").join(version);
        write(&codec, "alunan.toml", &manifest("codec"));
        write(
            &codec,
            "src/lib.alu",
            "pub struct Token { n: Int }
            pub fn make() -> Token { Token { n: 0 } }
            pub fn read(t: Token) -> Int { t.n }",
        );
    }
    ok(&dir, &["check"]);
    write(&dir, "alunan.toml", &(manifest("app") + EDGES));
    err(&dir, &["check", "--locked"], "stale");
    let invalid = super::command(&dir, &["check"]);
    let error = String::from_utf8_lossy(&invalid.stderr);
    assert_eq!(invalid.status.code(), Some(2), "{error}");
    for detail in [
        "Token refers to a different struct declaration",
        "vendor/v2/src/lib.alu",
        "vendor/v1/src/lib.alu",
    ] {
        assert!(error.contains(detail), "{error}");
    }
}
