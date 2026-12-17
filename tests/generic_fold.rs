use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const MAIN: &str = include_str!("packages/generic-fold/src/main.alu");
const FOLD: &str = include_str!("packages/generic-fold/fold/src/lib.alu");

fn package() -> tempfile::TempDir {
    let dir = tempfile::tempdir_in("tests/packages").unwrap();
    for (file, source) in [
        (
            "alunan.toml",
            include_str!("packages/generic-fold/alunan.toml"),
        ),
        (
            "fold/alunan.toml",
            include_str!("packages/generic-fold/fold/alunan.toml"),
        ),
        ("src/main.alu", MAIN),
        ("fold/src/lib.alu", FOLD),
    ] {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    dir
}

fn invoke(dir: &Path, args: &[&str]) -> Output {
    invoke_with_home(dir, dir, args)
}

fn invoke_with_home(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env("HOME", home)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn one_fold_visits_edges_and_ranges_in_order() {
    let package = package();
    let dir = package.path();
    for root in [dir.to_owned(), dir.join("fold")] {
        let check = invoke(&root, &["check"]);
        assert!(check.status.success(), "{check:?}");
    }
    let run = invoke(dir, &["run"]);
    assert!(run.status.success(), "{run:?}");
    let build = invoke(dir, &["build", "-o", "native"]);
    assert!(build.status.success(), "{build:?}");
    assert_eq!(Command::new(dir.join("native")).output().unwrap(), run);
}

fn reject(file: &str, source: &str, reason: &str) {
    let package = package();
    rejected_edit(package.path(), file, source, reason);
}

fn rejected_edit(dir: &Path, file: &str, source: &str, reason: &str) -> Output {
    fs::write(dir.join(file), source).unwrap();
    let check = invoke(dir, &["check"]);
    let error = String::from_utf8_lossy(&check.stderr);
    assert_eq!(check.status.code(), Some(2), "{error}");
    assert!(error.contains(file) && error.contains(reason), "{error}");
    assert_eq!(invoke(dir, &["run"]), check);
    assert_eq!(invoke(dir, &["build", "-o", "native"]), check);
    check
}

#[test]
fn cached_fold_rechecks_the_helper_and_uses_the_current_callback() {
    let package = package();
    let dir = package.path();
    let original = invoke(dir, &["run"]);
    assert!(original.status.success(), "{original:?}");
    let fresh = |args: &[&str]| invoke_with_home(dir, tempfile::tempdir().unwrap().path(), args);
    let helper = "fold/src/lib.alu";
    for (edit, reason) in [
        (FOLD.replace("T: Copy", "T"), "Copy"),
        (
            FOLD.replace("items[i]", "items[items.len()]"),
            "cannot prove the record index",
        ),
    ] {
        let error = rejected_edit(dir, helper, &edit, reason);
        assert_eq!(error, fresh(&["check"]));
    }
    fs::write(dir.join(helper), FOLD).unwrap();
    let error = rejected_edit(
        dir,
        "src/main.alu",
        &MAIN.replace("items, 1, target", "items, 1, limit"),
        "callback `limit` does not match",
    );
    assert_eq!(error, fresh(&["check"]));
    let main = dir.join("src/main.alu");
    fs::write(&main, MAIN.replace("edge.target", "edge.at")).unwrap();
    let changed = invoke(dir, &["run"]);
    assert_eq!(changed, fresh(&["run"]));
    assert_eq!(changed.status.code(), Some(3), "{changed:?}");
    let build = invoke(dir, &["build", "-o", "native"]);
    assert!(build.status.success(), "{build:?}");
    assert_eq!(Command::new(dir.join("native")).output().unwrap(), changed);
    fs::write(main, MAIN).unwrap();
    assert_eq!(invoke(dir, &["run"]), original);
}

#[test]
fn an_unused_helper_cannot_transfer_a_named_element_implicitly() {
    let package = package();
    let root = package.path().join("fold");
    let source = FOLD.replace(
        "acc = step(acc, items[i]);",
        "let item = items[i]; acc = step(acc, item);",
    );
    let file = root.join("src/lib.alu");
    fs::write(&file, &source).unwrap();
    let error = invoke(&root, &["check"]);
    assert_eq!(error.status.code(), Some(2), "{error:?}");
    assert!(
        String::from_utf8_lossy(&error.stderr).contains("use move"),
        "{error:?}"
    );
    for arg in ["copy item", "move item"] {
        fs::write(&file, source.replace("item);", &format!("{arg});"))).unwrap();
        let check = invoke(&root, &["check"]);
        assert!(check.status.success(), "{check:?}");
    }
}

#[test]
fn a_move_only_record_cannot_be_folded_by_value() {
    reject(
        "src/main.alu",
        r#"use folds::fold;
struct Task { id: usize }
fn take(acc: usize, task: Task) -> usize { task.id }
fn main() -> Int {
    let tasks = &[Task { id: 1 }];
    if fold(tasks, 0, take) == 1 { return 0; }
    1
}"#,
        "slice elements must implement Copy",
    );
}

#[test]
fn folding_a_view_preserves_the_sequence_loan_and_cleanup() {
    reject(
        "src/main.alu",
        &MAIN.replace("defer Sequence.free(move edges, alloc);", ""),
        "without Sequence.free",
    );
    reject(
        "src/main.alu",
        &MAIN.replace(
            "let items = edges.items();",
            "let copied = copy edges; let items = copied.items();",
        ),
        "cannot copy",
    );
    reject(
        "src/main.alu",
        &MAIN.replace(
            "let items = edges.items();",
            "let items = edges.items();
             discard appendGrowing(&mut edges, Edge { target: 3, at: 6 }, alloc);",
        ),
        "invalidate borrowed items",
    );
}

#[test]
fn fold_requires_a_matching_seed_and_callback() {
    reject(
        "src/main.alu",
        &MAIN.replace("items, 1, target", "items, false, target"),
        "expected usize, found Bool",
    );
    reject(
        "src/main.alu",
        &MAIN.replace(
            "-> usize { digit(acc, edge.at) }",
            "-> Result<usize, Overflow> { Ok(digit(acc, edge.at)) }",
        ),
        "callback `offset` does not match",
    );
    reject(
        "src/main.alu",
        &MAIN
            .replace("fn offset(", "fn offset(prefix: usize, ")
            .replace("items, 1, offset", "items, 1, bind(offset, 1)"),
        "expected a named callback",
    );
}

#[test]
fn a_pure_step_cannot_gain_output_authority() {
    let main = MAIN
        .replace("use alloc::*;", "use alloc::*;\nuse std::io::Stdout;")
        .replace("Free<A> {", "Free<A>, Stdout {")
        .replace(
            "-> usize { digit(acc, edge.at) }",
            "-> usize needs Stdout { discard Stdout.line(b\"edge\"); digit(acc, edge.at) }",
        );
    reject("src/main.alu", &main, "requires an effect-free callback");
}
