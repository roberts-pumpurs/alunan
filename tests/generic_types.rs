use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const MAIN: &str = include_str!("packages/generic-types/src/main.alu");
const FLAGS: &str = include_str!("packages/generic-types/src/flags.alu");
const HITS: &str = include_str!("packages/generic-types/src/hits.alu");

fn package() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    for (file, source) in [
        (
            "alunan.toml",
            include_str!("packages/generic-types/alunan.toml"),
        ),
        ("src/main.alu", MAIN),
        ("src/flags.alu", FLAGS),
        ("src/hits.alu", HITS),
    ] {
        fs::write(dir.path().join(file), source).unwrap();
    }
    dir
}

fn invoke(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env("HOME", home)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn two_modules_use_the_same_record_and_accessor_at_different_types() {
    let package = package();
    let dir = package.path();
    let check = invoke(dir, dir, &["check"]);
    assert!(check.status.success(), "{check:?}");
    let run = invoke(dir, dir, &["run"]);
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"disabled\n");
    let build = invoke(dir, dir, &["build", "-o", "native"]);
    assert!(build.status.success(), "{build:?}");
    assert_eq!(Command::new(dir.join("native")).output().unwrap(), run);
}

fn reject_caller(edit: &str, reason: &str) {
    let package = package();
    let dir = package.path();
    fs::write(
        dir.join("src/main.alu"),
        MAIN.replace("let n = value(move a);", edit),
    )
    .unwrap();
    let check = invoke(dir, dir, &["check"]);
    let error = String::from_utf8_lossy(&check.stderr);
    assert_eq!(check.status.code(), Some(2), "{error}");
    assert!(
        error.contains("main.alu:") && error.contains(reason),
        "{error}"
    );
    assert_eq!(invoke(dir, dir, &["run"]), check);
    assert_eq!(invoke(dir, dir, &["build", "-o", "native"]), check);
}

#[test]
fn a_number_hit_cannot_initialize_a_boolean_hit() {
    reject_caller(
        "let b: Hit<Bool> = move a; let n = b.line;",
        "expected Hit<Bool>, found Hit<usize>",
    );
}

#[test]
fn a_copyable_payload_does_not_make_the_record_copyable() {
    reject_caller("let n = value(copy a);", "does not implement Copy");
}

#[test]
fn cached_runs_match_clean_runs_after_caller_and_accessor_edits() {
    let package = package();
    let dir = package.path();
    let run = || {
        let cached = invoke(dir, dir, &["run"]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(cached, invoke(dir, clean.path(), &["run"]));
        cached
    };
    let flags = dir.join("src/flags.alu");
    let hits = dir.join("src/hits.alu");
    let number = FLAGS
        .replace("Hit<Bool>", "Hit<usize>")
        .replace("value: false", "value: 7")
        .replace("value(move b)", "value(move b) == 7");
    fs::write(&flags, number).unwrap();
    let first = run();
    assert!(first.status.success(), "{first:?}");
    assert_eq!(first.stdout, b"enabled\n");

    fs::write(flags, FLAGS).unwrap();
    let changed = run();
    assert!(changed.status.success(), "{changed:?}");
    assert_eq!(changed.stdout, b"disabled\n");

    fs::write(&hits, HITS.replace("hit.value", "hit.line")).unwrap();
    let broken = run();
    assert_eq!(broken.status.code(), Some(2), "{broken:?}");
    let error = String::from_utf8_lossy(&broken.stderr);
    assert!(
        error.contains("hits.alu:") && error.contains("expected Bool, found usize"),
        "{error}"
    );

    fs::write(hits, HITS).unwrap();
    assert_eq!(run(), changed);
}

#[test]
fn inferred_payloads_transfer_a_record_or_a_scalar() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    fs::write(
        dir.join("main.alu"),
        r#"struct Match { line: usize, start: usize, end: usize }
struct Entry<V> { item: V }

fn take<T>(e: Entry<T>) -> T {
    let { item } = move e;
    move item
}

fn main() -> Int {
    let m = Match { line: 42, start: 5, end: 9 };
    let entry = Entry { item: move m };
    let row = take(move entry);
    let flag = Entry { item: true };
    if take(move flag) && row.line == 42 && row.start == 5 && row.end == 9 { return 0; }
    1
}"#,
    )
    .unwrap();
    let run = invoke(dir, dir, &["run", "main.alu"]);
    assert!(run.status.success(), "{run:?}");
    let build = invoke(dir, dir, &["build", "main.alu", "-o", "native"]);
    assert!(build.status.success(), "{build:?}");
    assert_eq!(Command::new(dir.join("native")).output().unwrap(), run);
}

fn reject(source: &str, reason: &str) {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    fs::write(dir.join("main.alu"), source).unwrap();
    let check = invoke(dir, dir, &["check", "main.alu"]);
    let error = String::from_utf8_lossy(&check.stderr);
    assert_eq!(check.status.code(), Some(2), "{error}");
    assert!(error.contains(reason), "{source}: {error}");
}

#[test]
fn unused_helpers_must_resolve_calls_and_distinguish_type_parameters() {
    reject(
        "fn bad<T>(x: T) -> T { absent(x) } fn main() -> Int { 0 }",
        "unknown function `absent`",
    );
    reject(
        "fn bad<T, U>(x: T, y: U) -> U { x } fn main() -> Int { 0 }",
        "expected type parameter 2, found type parameter 1",
    );
}

#[test]
fn a_repeated_parameter_requires_the_same_type_in_both_arguments() {
    reject(
        r#"struct Slot<X> { value: X }
fn first<T>(a: Slot<T>, b: Slot<T>) -> T { a.value }
fn main() -> Int {
    let flag = Slot { value: false };
    let n = Slot { value: 42 };
    let choice = first(move flag, move n);
    0
}"#,
        "expected Slot<Bool>, found Slot<usize>",
    );
}

#[test]
fn a_substitution_cannot_hide_a_loan_an_allocator_or_a_move_only_field() {
    reject(
        r#"struct Cell<T> { value: T }
fn main() -> Int { let n = Cell { value: b"out" }; 0 }"#,
        "without borrowed views or owned resources",
    );
    reject(
        "use alloc::*; struct Bad<A> { buf: Buffer<A>, n: A } fn main() -> Int { 0 }",
        "ordinary type arguments cannot own storage",
    );
    reject(
        r#"struct Row { n: usize }
struct Boxed<T> implements Copy { item: T }
fn main() -> Int {
    let r = Row { n: 9 };
    let b = Boxed { item: move r };
    let c = copy b;
    0
}"#,
        "move-only type Row",
    );
}

#[test]
fn unused_records_check_fixed_fields_and_parameter_roles() {
    reject(
        "struct Row { n: usize } struct Boxed<T> implements Copy { row: Row, item: T } fn main() -> Int { 0 }",
        "move-only type Row",
    );
    reject(
        "struct Boxed<'a, T> { item: T } fn main() -> Int { 0 }",
        "cannot share a record with stored lifetimes",
    );
    reject(
        "struct Slot<usize> { x: usize } fn main() -> Int { 0 }",
        "cannot redefine usize",
    );
}
