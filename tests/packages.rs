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
fn managed(dir: &Path) -> std::ffi::OsString {
    let mut value = std::ffi::OsString::from("managed:");
    value.push(dir);
    value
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
fn workspace_membership_agrees_from_both_roots_and_every_member() {
    let tmp = setup();
    let outer = tmp.path();
    let inner = outer.join("nested");
    let device = inner.join("device");
    write(&inner, "alunan.toml", "[workspace]\nmembers=['device']");
    write(&device, "alunan.toml", &manifest("device"));
    write(&device, "src/main.alu", "fn main() -> Unit {}");
    ok(outer, &["check"]);
    ok(&inner, &["check"]);
    ok(&device, &["run", "--locked"]);
    let locks = [outer, &inner].map(|dir| dir.join("alunan.lock"));
    let original = locks.each_ref().map(|path| fs::read(path).unwrap());

    std::os::unix::fs::symlink("nested/device", outer.join("alias")).unwrap();
    write(
        outer,
        "alunan.toml",
        "[workspace]\nmembers=['app','shared','alias']",
    );
    for cwd in [outer, &inner, &device, &outer.join("app/src")] {
        for action in ["check", "build", "run"] {
            let result = command(cwd, &[action]);
            assert_eq!(result.status.code(), Some(2), "{cwd:?} {action}");
            let error = String::from_utf8(result.stderr).unwrap();
            for path in [outer, &inner, &device] {
                let manifest = path.join("alunan.toml").canonicalize().unwrap();
                assert!(error.contains(manifest.to_str().unwrap()), "{error}");
            }
            assert!(error.contains("belongs to two workspaces"), "{error}");
        }
    }
    assert_eq!(
        locks.each_ref().map(|path| fs::read(path).unwrap()),
        original
    );
    assert!(!device.join("alunan.lock").exists());
    assert!(!outer.join("target").exists());
    assert!(!inner.join("target").exists());
}

#[test]
fn workspace_only_manifest_cannot_silently_drop_a_dependency() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "alunan.toml",
        "[workspace]\nmembers=['app','shared']\n[dependencies]\nshared={path='shared'}",
    );
    err(
        &dir.join("app"),
        &["check"],
        "dependencies.shared requires [package]",
    );
    assert!(!dir.join("alunan.lock").exists());
}

#[test]
fn workspace_members_must_find_the_same_lock_but_dependencies_can_live_elsewhere() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let root = dir.join("workspace");
    let lib = dir.join("library");
    let package = manifest("app") + "[dependencies]\nlibrary={path='../library'}\n[workspace]\n";
    write(&lib, "alunan.toml", &manifest("library"));
    write(&lib, "src/lib.alu", "pub fn status() -> Int { 0 }");
    write(
        &root,
        "src/main.alu",
        "use library::status; fn main() -> Int { status() }",
    );
    std::os::unix::fs::symlink("../library", root.join("alias")).unwrap();
    for member in ["../library", "alias"] {
        write(
            &root,
            "alunan.toml",
            &format!("{package}members=['{member}']"),
        );
        err(&root, &["check"], "outside the workspace root");
        assert!(!root.join("alunan.lock").exists());
    }
    write(&root, "alunan.toml", &format!("{package}members=['.']"));
    err(&root, &["check"], "duplicate workspace member");
    write(&root, "alunan.toml", &format!("{package}members=[]"));
    ok(&root, &["check"]);
    ok(&root.join("src"), &["run", "--locked"]);
    assert!(!lib.join("alunan.lock").exists());
}

#[test]
fn workspace_build_rejects_two_binaries_sharing_a_destination() {
    let tmp = setup();
    let dir = tmp.path();
    write(dir, "shared/src/bin/app.alu", "fn main() -> Unit {}");
    let target = dir.join("target").join(env!("ALUNAN_TARGET"));
    write(&target, "app/app", "last good build");
    std::os::unix::fs::symlink("app", target.join("shared")).unwrap();
    err(dir, &["build", "--workspace"], "duplicate build output");
    assert_eq!(
        fs::read(target.join("app/app")).unwrap(),
        b"last good build"
    );
    assert_eq!(fs::read_dir(target.join("app")).unwrap().count(), 1);
}

#[test]
fn selected_binary_cannot_install_over_a_sibling_module_or_add_a_new_root() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "app/src/bin/client.alu",
        "mod command; fn main() -> Int { command::status() }",
    );
    let module = "app/src/bin/command/mod.alu";
    let source = "pub fn status() -> Int { 0 }";
    write(dir, module, source);
    std::os::unix::fs::symlink("app/src/bin", dir.join("alias")).unwrap();
    ok(dir, &["check", "-p", "app", "--bin", "client"]);
    for path in [module, "alias/command/mod.alu", "alias/new.alu"] {
        err(
            dir,
            &["build", "--locked", "-p", "app", "--bin", "app", "-o", path],
            "cannot replace",
        );
    }
    assert_eq!(fs::read_to_string(dir.join(module)).unwrap(), source);
    assert!(!dir.join("app/src/bin/new.alu").exists());
    // The path enters src through one link and leaves it through another.
    fs::rename(dir.join("app/src/bin/command"), dir.join("parser")).unwrap();
    std::os::unix::fs::symlink("../../../parser", dir.join("app/src/bin/command")).unwrap();
    err(
        dir,
        &[
            "build",
            "--locked",
            "-p",
            "app",
            "--bin",
            "app",
            "-o",
            "alias/command/mod.alu",
        ],
        "cannot replace",
    );
    ok(dir, &["run", "--locked", "-p", "app", "--bin", "client"]);
}

#[test]
fn default_output_does_not_create_directories_inside_a_proof_project() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared")
            + "[verify.claim]\nkind='lean'\nroot='lib::value'\nproject='verify'\nspec='Spec.answer'\nproof='Proof.answer'\n"),
    );
    let project = dir.join("shared/verify");
    fs::create_dir(&project).unwrap();
    std::os::unix::fs::symlink(&project, dir.join("target")).unwrap();
    err(dir, &["build", "-p", "app"], "cannot replace");
    assert_eq!(fs::read_dir(project).unwrap().count(), 0);
}

#[test]
fn package_build_preserves_manifests_lock_and_unselected_roots() {
    let tmp = setup();
    let dir = tmp.path();
    write(dir, "app/src/bin/other.alu", "fn main() -> Unit {}");
    ok(dir, &["check"]);
    fs::hard_link(dir.join("app/alunan.toml"), dir.join("alias")).unwrap();
    for path in [
        "alunan.toml",
        "alunan.lock",
        "alias",
        "shared/alunan.toml",
        "app/src/bin/other.alu",
    ] {
        let before = fs::read(dir.join(path)).unwrap();
        err(
            dir,
            &["build", "--locked", "-p", "app", "--bin", "app", "-o", path],
            "cannot replace",
        );
        assert_eq!(fs::read(dir.join(path)).unwrap(), before);
    }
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
fn a_reexport_keeps_the_declaring_packages_record_identity() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/src/inner.alu",
        "pub struct Boxed<T> { pub data: T } pub fn value<U>(item: Boxed<U>) -> U { item.data }",
    );
    let caller = r#"use api::{Boxed as Imported, value};
struct Boxed<Item> { data: Item }
fn main() -> Int {
    let input: Imported<Bool> = Imported { data: true };
    if value(move input) { return 0; }
    1
}"#;
    write(dir, "app/src/main.alu", caller);
    ok(dir, &["run", "-p", "app"]);
    let local = caller.replace("Imported<Bool> = Imported", "Boxed<Bool> = Boxed");
    write(dir, "app/src/main.alu", &local);
    let invalid = command(dir, &["check", "-p", "app", "--locked"]);
    let error = String::from_utf8_lossy(&invalid.stderr);
    assert_eq!(invalid.status.code(), Some(2), "{error}");
    for message in [
        "value(move input)",
        "different struct declaration",
        "shared/src/inner.alu",
        "struct Boxed<Item>",
    ] {
        assert!(error.contains(message), "{error}");
    }
}
#[test]
fn typed_sequence_stores_a_reexported_record_after_an_odd_sized_byte_allocation() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/src/inner.alu",
        "pub struct Boxed<T> implements Copy { pub data: T } pub fn value<U>(item: Boxed<U>) -> U { item.data }",
    );
    let caller = r#"use api::{Boxed as Imported, value};
use alloc::*;
fn main() -> Int needs Alloc, Free, Reset {
    let mut pool = Arena.fixed(64);
    let status = with allocator(pool) as a<A> {
        let mut marker: Buffer<A> = Buffer.empty();
        defer Buffer.free(move marker, a);
        discard appendGrowing(&mut marker, b"x", a);
        let mut rows: Sequence<Imported<usize>, A> = Sequence.empty();
        defer Sequence.free(move rows, a);
        discard appendGrowing(&mut rows, Imported { data: 7 }, a);
        if rows.len() > 0 { rows[0] = Imported { data: 42 }; }
        let items = rows.items();
        if items.len() == 1 {
            let item = items[0];
            value(move item) == 42 && marker.bytes().len() == 1
        } else { false }
    };
    pool.reset();
    if status { 0 } else { 1 }
}"#;
    write(dir, "app/src/main.alu", caller);
    let interpreted = ok(dir, &["run", "-p", "app"]);
    ok(dir, &["build", "--locked", "-p", "app", "-o", "stored"]);
    assert_eq!(
        Command::new(dir.join("stored")).output().unwrap(),
        interpreted
    );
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

#[test]
fn scoped_workers_require_grants_and_cannot_share_handler_state() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = r#"
use std::thread::{Threads,parallel};
use std::io::{Stdout, line};
fn work(i: usize, n: usize) -> Int needs Stdout, Stall {
    if i >= n { return 1; }
    match line(b"worker") { Ok(_) => 0, Err(_) => 2, }
}
fn main() -> Int needs Threads, Stdout, Stall { parallel(work) }
"#;
    write(dir, "workers.alu", source);
    ok(dir, &["build", "workers.alu", "-o", "jobs"]);
    let denied = Command::new(dir.join("jobs"))
        .env_remove("ALUNAN_THREADS")
        .output()
        .unwrap();
    assert_eq!(denied.status.code(), Some(2));
    assert!(denied.stdout.is_empty());
    let run = Command::new(dir.join("jobs"))
        .env("ALUNAN_THREADS", "all")
        .output()
        .unwrap();
    assert!(run.status.success());
    assert_eq!(
        run.stdout.iter().filter(|b| **b == b'\n').count(),
        std::thread::available_parallelism().unwrap().get()
    );
    write(
        dir,
        "workers.alu",
        r#"
use std::thread::{Threads,parallel};
fn leaf(i: usize, n: usize) -> Int { 0 }
fn helper() -> Int needs Threads { parallel(leaf) }
fn work(i: usize, n: usize) -> Int needs Threads { helper() }
fn main() -> Int needs Threads { parallel(work) }
"#,
    );
    err(
        dir,
        &["check", "workers.alu"],
        "cannot start another parallel group",
    );
    let invalid = r#"
use std::thread::{Threads,parallel};
effect Set { fn write() -> Unit; }
handler Local(state: &mut [u8]) implements Set {
    fn write() -> Unit { if state.len() > 0 { state[0] = 1u8; } }
}
fn work(i: usize,n:usize) -> Int needs Set { Set.write(); 0 }
fn main() -> Int needs Threads {
    let mut state = [0u8;1];
    handle parallel(work) with Local(&mut state)
}"#;
    write(dir, "workers.alu", invalid);
    for cmd in ["check", "build", "run"] {
        err(dir, &[cmd, "workers.alu"], "worker cannot share");
    }
}

fn joined_worker(source: &str, script: &str, output: &[u8]) {
    let dir = tempfile::tempdir().unwrap();
    let launch = with_faults(dir.path(), source, include_str!("library/consume-worker.c"));
    let status = Command::new("sh")
        .arg(script)
        .arg(launch.get_program())
        .status()
        .unwrap();
    assert!(status.success());
    ok(dir.path(), &["build", "caller.alu", "-o", "linked"]);
    let out = Command::new(dir.path().join("linked"))
        .env("ALUNAN_THREADS", "one")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(17));
    assert_eq!(out.stdout, output);
}

#[test]
fn consume_on_worker_joins_before_releasing_the_owner() {
    joined_worker(
        include_str!("library/consume-worker.alu"),
        "tests/library/consume-worker.sh",
        b"sent",
    );
}

#[test]
fn mutate_on_worker_returns_the_original_storage_to_the_parent() {
    joined_worker(
        include_str!("library/mutate-worker.alu"),
        "tests/library/mutate-worker.sh",
        b"wentwend",
    );
}

fn observe_worker_slices(method: &str, source: &str, script: &str) {
    let dir = tempfile::tempdir().unwrap();
    let launch = with_faults(dir.path(), source, include_str!("library/split-workers.c"));
    let status = Command::new("sh")
        .arg(script)
        .arg(launch.get_program())
        .status()
        .unwrap();
    assert!(status.success());
    let report = ok(dir.path(), &["explain", "--host", "caller.alu"]);
    let text = String::from_utf8(report.stdout).unwrap();
    assert!(text.contains(&format!("binding Threads.{method}  ALUNAN_THREADS=all")));
    assert!(text.contains(&format!("main -> {method} -> Threads.count")));
    for target in ["wasm32-wasip2", "wasm32-wasip3", "thumbv6m-none-eabi"] {
        err(
            dir.path(),
            &["check", "--target", target, "caller.alu"],
            "no binding for Threads",
        );
    }
}

#[test]
fn split_on_workers_joins_both_ranges_before_parent_access() {
    observe_worker_slices(
        "splitOnWorkers",
        include_str!("library/split-workers.alu"),
        "tests/library/split-workers.sh",
    );
}

#[test]
fn partition_on_workers_joins_every_range_before_parent_access() {
    observe_worker_slices(
        "partitionOnWorkers",
        include_str!("library/partition-workers.alu"),
        "tests/library/partition-workers.sh",
    );
}

#[test]
fn cut_on_workers_joins_disjoint_records_before_parent_access() {
    observe_worker_slices(
        "cutOnWorkers",
        include_str!("library/cut-workers.alu"),
        "tests/library/cut-workers.sh",
    );
}

#[test]
fn cut_on_workers_uses_full_offsets_and_invokes_empty_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let source = r#"
use alloc::*;
use std::io::Stdout;
use std::thread::{Threads, WorkerCut, cutOnWorkers};

fn worker(index: usize, data: &mut [u8]) -> Int needs Stdout {
    let labels = b"ABC";
    if index >= labels.len() { return 7; }
    if data.len() == 0 { discard Stdout.write(b"!"); }
    let mut i = 0;
    while i < data.len() {
        data[i] = labels[index];
        i += 1;
    }
    0
}

fn main<A>(alloc: &mut Allocator<A>) -> Int needs Alloc<A>, Free<A>, Threads, Stall, Stdout {
    let mut buffer: Buffer<A> = Buffer.empty();
    defer Buffer.free(move buffer, alloc);
    discard appendGrowing(&mut buffer, b"INPUT", alloc);
    let status = cutOnWorkers(&mut buffer, &[CUTS], worker);
    discard Stdout.write(buffer.bytes());
    status
}
"#;
    let wide = "x".repeat(260);
    let marked = format!("{}BBC", "A".repeat(257));
    for (input, cuts, expected) in [
        ("xyz", &[][..], "AAA"),
        ("xyz", &[1, 1], "!ACC"),
        ("xyz", &[0, 3], "!!BBB"),
        ("", &[0, 0], "!!!"),
        (wide.as_str(), &[257, 259], marked.as_str()),
    ] {
        let plan = cuts
            .iter()
            .map(|at| format!("WorkerCut {{ at: {at} }}"))
            .collect::<Vec<_>>()
            .join(", ");
        let caller = source.replace("INPUT", input).replace("CUTS", &plan);
        write(dir.path(), "caller.alu", &caller);
        ok(dir.path(), &["build", "caller.alu", "-o", "linked"]);
        let out = Command::new(dir.path().join("linked"))
            .env("ALUNAN_THREADS", "all")
            .output()
            .unwrap();
        let enough = std::thread::available_parallelism().unwrap().get() > cuts.len();
        let (status, bytes) = if enough { (0, expected) } else { (2, input) };
        assert_eq!(out.status.code(), Some(status), "{plan}");
        assert_eq!(out.stdout, bytes.as_bytes(), "{plan}");
    }
}

#[test]
fn worker_slices_accept_empty_parts_and_exclude_spare_capacity() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("library/split-workers.alu")
        .replace("discard Stdout.write(&data[0..data.len()]);", "")
        .replace(
            "if Threads.stopping() { return 9; }",
            "if data.len() == 0 { return 9; }",
        )
        .replace("if index == 0 { return 17; }", "");
    for (method, input, argument, status, expected) in [
        ("splitOnWorkers", "abcde", 0, 9, "RRRRR"),
        ("splitOnWorkers", "abcde", 2, 0, "LLRRR"),
        ("splitOnWorkers", "abcde", 5, 9, "LLLLL"),
        ("splitOnWorkers", "abcde", 6, 2, "abcde"),
        ("splitOnWorkers", "", 0, 9, ""),
        ("splitOnWorkers", "", 1, 2, ""),
        ("partitionOnWorkers", "abcde", 2, 0, "LLLRR"),
        ("partitionOnWorkers", "abcd", 2, 0, "LLRR"),
        ("partitionOnWorkers", "", 2, 9, ""),
    ] {
        let caller = source
            .replace("splitOnWorkers", method)
            .replace("abcde", input)
            .replace("buffer, 2, worker", &format!("buffer, {argument}, worker"));
        write(dir.path(), "caller.alu", &caller);
        ok(dir.path(), &["build", "caller.alu", "-o", "linked"]);
        let out = Command::new(dir.path().join("linked"))
            .env("ALUNAN_THREADS", "all")
            .output()
            .unwrap();
        let (code, bytes) = if std::thread::available_parallelism().unwrap().get() < 2 {
            (2, input)
        } else {
            (status, expected)
        };
        assert_eq!(
            out.status.code(),
            Some(code),
            "{method}({input}, {argument})"
        );
        assert_eq!(
            out.stdout,
            bytes.as_bytes(),
            "{method}({input}, {argument})"
        );
    }
}

#[test]
fn split_on_workers_requires_exclusive_access_and_an_isolated_callback() {
    check_worker_loan(include_str!("library/split-workers.alu"));
}

#[test]
fn partition_on_workers_requires_exclusive_access_and_an_isolated_callback() {
    let source =
        include_str!("library/split-workers.alu").replace("splitOnWorkers", "partitionOnWorkers");
    check_worker_loan(&source);
}

#[test]
fn cut_on_workers_requires_exclusive_access_and_an_isolated_callback() {
    check_worker_loan(include_str!("library/cut-workers.alu"));
}

fn check_worker_loan(source: &str) {
    let dir = tempfile::tempdir().unwrap();
    for (invalid, reason) in [
        (
            source
                .replace("let status =", "let old = buffer.bytes(); let status =")
                .replace("write(buffer.bytes())", "write(old)"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("data[i] = byte", "data[data.len()] = byte"),
            "cannot prove the byte index is below the slice length",
        ),
        (
            source.replace("OnWorkers(&mut buffer", "OnWorkers(buffer"),
            "borrow the buffer",
        ),
        (
            source.replace("Threads, Stall, Stdout", "Stall, Stdout"),
            "requires Threads",
        ),
        (
            source.replace("Threads, Stall, Stdout", "Threads, Stdout"),
            "requires Stall",
        ),
        (
            source
                .replace("Threads, Stall, Stdout", "Threads, Stall")
                .replace("discard Stdout.write(buffer.bytes());", ""),
            "worker requires Stdout",
        ),
        (
            source
                .replace("worker(index:", "worker(tag: Bytes, index:")
                .replace(", worker)", r#", bind(worker, b"tag"))"#),
            "require an unbound callback",
        ),
        (
            source.replace("needs Threads, Stdout", "needs Threads, Stdout, Panic"),
            "violates NoRaise",
        ),
        (
            source
                .replace(
                    "use std::thread::{Threads,",
                    "use std::thread::{Threads, parallel,",
                )
                .replace(
                    "fn worker",
                    "fn leaf(i: usize, n: usize) -> Int { 0 }\nfn worker",
                )
                .replace("return 17;", "return parallel(leaf);"),
            "cannot start another parallel group",
        ),
    ] {
        write(dir.path(), "invalid.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(dir.path(), &[cmd, "invalid.alu"], reason);
        }
    }
}

#[test]
fn mutate_on_worker_requires_a_single_owner_and_an_isolated_callback() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("library/mutate-worker.alu");
    let call = "mutateOnWorker(&mut buffer, worker)";
    let free = "defer Buffer.free(move buffer, alloc);";
    let forward = "fn forward<A, E: NoRaise>(
        b: &mut Buffer<A>, f: fn(&mut [u8]) -> Int needs E
    ) -> Int needs Threads, Stall, E { mutateOnWorker(b, f) }";
    let leak = "fn leak(data: &mut [u8]) -> Bytes from data { &data[0..data.len()] }";
    let handler = "effect Put { fn send() -> Unit; }
        handler Local(state: &mut [u8]) implements Put {
            fn send() -> Unit { if state.len() > 0 { state[0] = 1u8; } }
        }";
    for (invalid, reason) in [
        (
            source
                .replace("let status =", "let old = buffer.bytes(); let status =")
                .replace("write(buffer.bytes())", "write(old)"),
            "invalidate borrowed bytes",
        ),
        (source.replace(free, ""), "without Buffer.free"),
        (
            source.replace(free, &format!("{free} {free}")),
            "already reserved by defer",
        ),
        (
            source.replace(call, "mutateOnWorker(buffer, worker)"),
            "borrow the buffer",
        ),
        (
            source.replace(call, "worker(buffer.bytesMut())"),
            "expected `&mut` and a byte array",
        ),
        (
            source.replace("Threads, Stall, Stdout", "Stall, Stdout"),
            "requires Threads",
        ),
        (
            source.replace("Threads, Stall, Stdout", "Threads, Stdout"),
            "requires Stall",
        ),
        (
            source
                .replace("Threads, Stall, Stdout", "Threads, Stall")
                .replace("discard Stdout.write(buffer.bytes());", ""),
            "worker requires Stdout",
        ),
        (
            source
                .replace("worker(data:", "worker(tag: Bytes, data:")
                .replace(call, r#"mutateOnWorker(&mut buffer, bind(worker, b"tag"))"#),
            "require an unbound callback",
        ),
        (
            source.replace("needs Threads, Stdout", "needs Threads, Stdout, Panic"),
            "violates NoRaise",
        ),
        (
            source
                .replace("fn main", &format!("{leak}\nfn main"))
                .replace(call, "mutateOnWorker(&mut buffer, leak)"),
            "callback `leak` does not match",
        ),
        (
            source
                .replace("fn main", &format!("{forward}\nfn main"))
                .replace(call, "forward(&mut buffer, worker)"),
            "worker scope requires a named worker",
        ),
        (
            source
                .replace("fn worker", &format!("{handler}\nfn worker"))
                .replace(
                    "needs Threads, Stdout {",
                    "needs Threads, Stdout, Put { Put.send();",
                )
                .replace("let status =", "let mut state = [0u8; 1]; let status =")
                .replace(call, &format!("handle {call} with Local(&mut state)")),
            "worker cannot share",
        ),
        (
            source
                .replace(
                    "Threads, mutateOnWorker",
                    "Threads, parallel, mutateOnWorker",
                )
                .replace(
                    "fn worker",
                    "fn leaf(i: usize, n: usize) -> Int { 0 }\nfn worker",
                )
                .replace("    17", "    parallel(leaf)"),
            "cannot start another parallel group",
        ),
    ] {
        write(dir.path(), "invalid.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(dir.path(), &[cmd, "invalid.alu"], reason);
        }
        for target in ["aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"] {
            err(
                dir.path(),
                &["check", "--target", target, "invalid.alu"],
                reason,
            );
        }
    }
}

#[test]
fn consume_on_worker_requires_exclusive_transfer_and_an_unbound_callback() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("library/consume-worker.alu");
    let call = "consumeOnWorker(move buffer, alloc, worker)";
    for (invalid, reason) in [
        (source.replace(call, &format!("let status = {call}; discard buffer.bytes(); status")), "moved buffer"),
        (source.replace(call, &format!("let bytes = buffer.bytes(); let status = {call}; discard Stdout.write(bytes); status")), "invalidate borrowed bytes"),
        (source.replace("worker(data:", "worker(other: Bytes, data:").replace("alloc, worker)", "alloc, bind(worker, b\"tag\"))"), "require an unbound callback"),
        (source.replace("Threads, Stall, Stdout", "Threads, Stdout"), "Stall"),
    ] {
        write(dir.path(), "invalid.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(dir.path(), &[cmd, "invalid.alu"], reason);
        }
    }
}

#[test]
fn parallel_joins_started_workers_before_releasing_the_table() {
    let dir = tempfile::tempdir().unwrap();
    let launch = with_faults(
        dir.path(),
        include_str!("library/worker-launch.alu"),
        include_str!("library/worker-launch.c"),
    );
    let status = Command::new("sh")
        .arg("tests/library/worker-launch.sh")
        .arg(launch.get_program())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn linux_thread_count_can_allocate_a_wider_affinity_mask() {
    let dir = tempfile::tempdir().unwrap();
    for rule in ["Alloc", "Free"] {
        write(
            dir.path(),
            "mask.alu",
            &format!(
                "use std::thread::Threads;
             fn count() -> usize needs Threads forbids {rule} {{ Threads.count() }}
             fn main() -> Unit needs Threads {{ discard count(); }}"
            ),
        );
        for cmd in ["check", "build", "run"] {
            err(
                dir.path(),
                &[cmd, "--target", "aarch64-unknown-linux-gnu", "mask.alu"],
                &format!("Threads.count violates forbids {rule}"),
            );
        }
    }
}

#[test]
fn unused_permissions_do_not_turn_core_storage_into_worker_storage() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    // Two arrays cross the native stack cutoff. No operation starts a worker.
    write(
        dir,
        "app.alu",
        r#"
        use std::net::NetAccept;
        use std::io::Stdout;
        fn main() -> Int needs NetAccept, Stdout {
            let buffer = [7u8; 1048576];
            let extra = [7u8; 1];
            if buffer[1048575] == extra[0] { return 0; }
            1
        }"#,
    );
    for target in [
        "aarch64-apple-darwin",
        "aarch64-unknown-linux-gnu",
        "x86_64-unknown-linux-gnu",
    ] {
        let c =
            String::from_utf8(ok(dir, &["dump-c", "--target", target, "app.alu"]).stdout).unwrap();
        assert!(!c.contains("_Thread_local"), "{target}");
        assert!(!c.contains("prepare_host"), "{target}");
    }
    ok(dir, &["run", "app.alu"]);
}

#[test]
fn a_directory_input_still_requires_a_grant_without_file_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "app.alu",
        r#"
        use std::fs::{PathPolicy, ReadDir};
        struct Config implements PathPolicy { const pattern: Bytes = b"config.toml" }
        fn main(root: &ReadDir<Config>) -> Int { 23 }
    "#,
    );
    ok(dir, &["build", "app.alu", "-o", "app"]);
    let mut launch = Command::new(dir.join("app"));
    launch.env_remove("ALUNAN_DIR_READ_Config");
    assert_eq!(launch.status().unwrap().code(), Some(2));
    launch.env("ALUNAN_DIR_READ_Config", managed(dir));
    assert_eq!(launch.status().unwrap().code(), Some(23));
}

#[test]
fn unused_service_is_not_a_launch_grant_and_missing_effect_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "app.alu",
        "use std::net::NetAccept; fn main() -> Unit needs NetAccept {}",
    );
    ok(dir, &["run", "app.alu"]);
    let report = ok(dir, &["explain", "--host", "app.alu"]);
    assert!(!String::from_utf8_lossy(&report.stdout).contains("ALUNAN_LISTEN"));
    write(
        dir,
        "app.alu",
        "use std::net::NetAccept; fn main() -> Unit { discard NetAccept.next(); }",
    );
    err(dir, &["check", "app.alu"], "requires");
    write(
        dir,
        "app.alu",
        "use std::net::{NetAccept, TcpStream, NetClose, withConnections};
         fn driver() -> Int { 0 }
         fn visit(s: &TcpStream) -> Unit {}
         fn main() -> Int needs NetAccept, NetClose, Stall, Suspend { withConnections(driver, visit) }",
    );
    let report = ok(dir, &["explain", "--host", "app.alu"]);
    let text = String::from_utf8(report.stdout).unwrap();
    assert!(text.contains("binding NetAccept.next  ALUNAN_LISTEN=IPv4:port or [IPv6]:port"));
    assert!(text.contains("network.c::serve_connections"));
    assert!(text.contains("binding NetClose.close  scoped TcpStream owner"));
    assert!(text.contains("network.c::close_stream"));
    assert!(!text.contains("NetConnect"));
}

#[test]
fn worker_report_traces_the_cpu_query_to_its_source_and_target() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "app.alu",
        "use std::thread::{Threads, parallel};
        use std::random::Entropy;
        fn worker(index: usize, total: usize) -> Int { 0 }
        fn main() -> Int needs Threads, Entropy { parallel(worker) }",
    );
    for (target, query) in [
        ("aarch64-apple-darwin", "sysconf"),
        ("aarch64-unknown-linux-gnu", "sched_getaffinity"),
        ("x86_64-unknown-linux-gnu", "sched_getaffinity"),
    ] {
        let out = ok(
            dir.path(),
            &["explain", "--host", "app.alu", "--target", target],
        );
        let report = String::from_utf8(out.stdout).unwrap();
        let site = report
            .lines()
            .find_map(|s| s.strip_prefix("request main -> parallel -> Threads.count at "))
            .unwrap();
        let (file, line) = site.rsplit_once(':').unwrap();
        let source = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        assert!(
            source
                .lines()
                .nth(line.parse::<usize>().unwrap() - 1)
                .unwrap()
                .contains("Threads.count()")
        );
        assert!(report.contains("binding Threads.parallel  ALUNAN_THREADS=all"));
        assert!(report.contains(&format!(
            "via {query}  src/adr_0071_host_environments/native.c::Threads_count"
        )));
        assert!(!report.contains("Entropy"));
    }
}

#[test]
fn matching_a_stream_signature_does_not_grant_host_io() {
    let dir = tempfile::tempdir().unwrap();
    for (name, method) in [
        (
            "Input",
            "fn read(dest: &mut [u8]) -> Result<{ n: usize | n <= dest.len() }, ReadError>;",
        ),
        (
            "Output",
            "fn line(bytes: Bytes) -> Result<Unit, WriteError>;",
        ),
        (
            "Diagnostics",
            "fn line(bytes: Bytes) -> Result<Unit, WriteError>;",
        ),
    ] {
        let src = format!(
            "use std::io::*; effect {name} {{ {method} }}
            fn main() -> Unit needs {name} {{}}"
        );
        write(dir.path(), "app.alu", &src);
        for cmd in ["check", "build", "run"] {
            err(
                dir.path(),
                &[cmd, "app.alu"],
                &format!("requires a handler for {name}"),
            );
        }
    }
}

#[test]
fn grep_binds_only_the_explicit_streams_behind_its_handlers() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let out = ok(&dir, &["explain", "--host", "grep.alu"]);
    let report = String::from_utf8(out.stdout).unwrap();
    for chain in [
        "StandardInput.read -> Stdin.read",
        "Terminal.line -> Stdout.line",
        "fail -> Stderr.line",
    ] {
        assert!(report.contains(chain), "{report}");
    }
    let bindings: Vec<_> = report
        .lines()
        .filter_map(|s| s.strip_prefix("binding "))
        .map(|s| s.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(bindings, ["Stderr.line", "Stdin.read", "Stdout.line"]);
}

#[test]
fn diagnostic_output_is_separate_and_requires_its_own_permission() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    for imports in ["*", "{Stdout, Stderr}"] {
        let app = format!(
            r#"use std::io::{imports};
            fn main() -> Unit needs Stdout, Stderr {{
                discard Stderr.line(b"failure");
                discard Stdout.line(b"data");
            }}"#
        );
        write(path, "app.alu", &app);
        let output = ok(path, &["run", "app.alu"]);
        assert_eq!(output.stdout, b"data\n");
        assert_eq!(output.stderr, b"failure\n");
        ok(path, &["build", "app.alu", "-o", "compiled"]);
        let native = Command::new(path.join("compiled")).output().unwrap();
        assert_eq!(native, output);
        for (replacement, reason) in [
            ("needs Stdout", "requires Stderr"),
            (
                "needs Stdout, Stderr forbids Stderr",
                "both needs and forbids Stderr",
            ),
            ("needs Stdout, Stderr forbids Wait", "violates forbids Wait"),
        ] {
            write(
                path,
                "app.alu",
                &app.replace("needs Stdout, Stderr", replacement),
            );
            err(path, &["check", "app.alu"], reason);
        }
    }
    write(
        path,
        "app.alu",
        "fn main() -> Unit needs Stderr { discard Stderr.line(b\"\"); }",
    );
    err(path, &["check", "app.alu"], "std::io::Stderr");
}

#[test]
fn a_local_threads_handler_requires_no_cpu_grant() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "app.alu",
        "effect Threads { fn count() -> usize; }
        handler Local implements Threads { fn count() -> usize { 3 } }
        fn ask() -> usize needs Threads { Threads.count() }
        fn main() -> Unit { discard handle ask() with Local; }",
    );
    let out = ok(
        dir.path(),
        &["explain", "--host", "app.alu", "--target", "wasm32-wasip2"],
    );
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(report.contains("request main -> ask -> Threads.count"));
    assert!(!report.contains("provider ") && !report.contains("binding "));
}

#[test]
fn wasi_report_selects_the_clock_interface_for_the_component_version() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library");
    for (target, clock) in [
        ("wasm32-wasip2", "wall-clock@0.2.12"),
        ("wasm32-wasip3", "system-clock@0.3.3"),
    ] {
        let out = ok(
            &dir,
            &["explain", "--host", "streams.alu", "--target", target],
        );
        let report = String::from_utf8(out.stdout).unwrap();
        assert!(report.contains(&format!("binding WallNow.now  wasi:clocks/{clock}")));
        assert!(report.contains("wasi.c::WallNow_now"));
        assert!(!report.contains("native.c"));
    }
}

#[test]
fn clock_kinds_and_private_readings_survive_cached_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = "use std::time::{WallNow, MonoNow, Mark, elapsedSince};
        fn main() -> Int needs WallNow, MonoNow {
            let start = match MonoNow.now() { Ok(m) => move m, Err(_) => {return 1;}, };
            discard elapsedSince(&start);
            0
        }";
    write(dir, "clock.alu", src);
    ok(dir, &["check", "clock.alu"]);
    for (bad, message) in [
        (
            src.replace("MonoNow.now", "WallNow.now"),
            "Mark, found WallInstant",
        ),
        (
            src.replace(
                "discard elapsedSince(&start);",
                "let fake = Mark { ticks: 0u64 };",
            ),
            "field `ticks` is private",
        ),
    ] {
        write(dir, "clock.alu", &bad);
        for action in ["check", "build", "run"] {
            err(dir, &[action, "clock.alu"], message);
        }
    }
}

#[path = "packages/search_text.rs"]
mod search_text;

#[test]
fn borrowed_record_results_keep_their_source_through_propagation_and_matches() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let source = include_str!("borrowed-message.alu");
    write(path, "main.alu", source);
    ok(path, &["run", "main.alu"]);
    ok(path, &["build", "main.alu", "-o", "message"]);
    assert!(
        Command::new(path.join("message"))
            .status()
            .unwrap()
            .success()
    );

    for (before, after) in [
        ("buf[2] = 4u8", "buf[1] = 4u8"),
        (
            "let data = message.bytes();",
            "let data = message.bytes(); buf[0] = 5u8;",
        ),
        ("match &result {", "buf[0] = 5u8; match &result {"),
        ("match move result {", "buf[0] = 5u8; match move result {"),
    ] {
        write(path, "main.alu", &source.replace(before, after));
        err(path, &["check", "main.alu"], "invalidate borrowed bytes");
    }
    for body in [
        "let mut local = [0u8; 1]; Ok(Message { data: &local[0..1], count: 1 })",
        "let mut local = [0u8; 1]; forward(&local[0..1])",
        "let mut local = [0u8; 1]; let m = forward(&local[0..1])?; Ok(move m)",
        "forward(other)",
        "match forward(other) { Ok(m) => Ok(move m), Err(e) => Err(move e), }",
    ] {
        let f = format!(
            "fn bad(input: Bytes, other: Bytes) -> Result<Message, Fault> from input {{ {body} }}"
        );
        write(path, "main.alu", &format!("{source}\n{f}"));
        err(
            path,
            &["check", "main.alu"],
            "borrowed bytes could escape their owner",
        );
    }
    write(
        path,
        "main.alu",
        r#"use alloc::*;
struct Mixed<A> { data: Buffer<A>, line: Bytes }
enum Fault { Empty }
fn bad<A>(state: Mixed<A>) -> Result<Mixed<A>, Fault> from state {
    Ok(move state)
}"#,
    );
    err(
        path,
        &["check", "main.alu"],
        "cannot both own storage and borrow views",
    );
}

#[test]
fn signed_record_results_keep_signed_order_and_fresh_fields_on_wasm32() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (source, message) in [
        (
            "fn bad() -> i64 { 9223372036854775808i64 }",
            "literal does not fit i64",
        ),
        (
            "fn bad() -> i64 { -9223372036854775809i64 }",
            "literal does not fit i64",
        ),
        ("fn bad(n: i64) -> Bool { n < 1u64 }", "expected i64"),
        (
            r#"fn bad(n: i64) -> u8 { if n < 0 {return b""[0];} 0u8 }"#,
            "cannot prove the byte index",
        ),
        (
            r#"struct Index { index: usize }
          enum E { Bad }
          fn choose(n: usize) -> Result<Index, E> { Ok(Index { index: n }) }
          fn work() -> Result<Unit, E> {
              let mut i = 0;
              while i < 2 {
                  let v = choose(i)?;
                  if i == 0 && v.index != 0 {return Ok(());}
                  if i == 1 {discard b"a"[v.index];}
                  i += 1;
              }
              Ok(())
          }"#,
            "cannot prove the byte index",
        ),
    ] {
        write(dir, "signed.alu", source);
        for target in ["aarch64-apple-darwin", "wasm32-wasip2"] {
            err(dir, &["check", "--target", target, "signed.alu"], message);
        }
    }
}

#[test]
fn counted_output_entropy_and_monotonic_time() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "app.alu",
        r#"
use std::time::{WallNow, MonoNow};
use std::random::{Entropy, RandomError};
use std::io::Stdout;
fn main() -> Int needs WallNow, MonoNow, Entropy, Stdout {
    let mut dest = [0u8;257];
    match Entropy.fill(&mut dest) {
        Err(RandomError.Range) => {},
        Err(_) => {return 1;},
        Ok(_) => {return 9;},
    };
    let mut i = 0;
    while i < dest.len() {
        if dest[i] != 0u8 { return 10; }
        i += 1;
    }
    match Entropy.fill(&mut dest[0..0]) { Ok(_) => {}, Err(_) => {return 11;}, };
    match Entropy.fill(&mut dest[0..256]) { Ok(_) => {}, Err(_) => {return 12;}, };
    let a = match MonoNow.now() { Ok(n) => move n, Err(_) => { return 2; }, };
    let b = match MonoNow.now() { Ok(n) => move n, Err(_) => { return 3; }, };
    if b.ticks() < a.ticks() { return 4; }
    let wall = match WallNow.now() { Ok(n) => move n, Err(_) => { return 5; }, };
    if wall.seconds() <= 0i64 || wall.nanoseconds() >= 1000000000u32 { return 6; }
    match Stdout.write(b"ok") {
        Ok(n) => { if n == 2 { return 0; } 7 },
        Err(_) => 8,
    }
}"#,
    );
    assert_eq!(ok(dir, &["run", "app.alu"]).stdout, b"ok");
}

fn with_faults(dir: &Path, caller: &str, faults: &str) -> Command {
    write(dir, "caller.alu", caller);
    let c = ok(dir, &["dump-c", "caller.alu"]);
    compile_with_faults(dir, &c.stdout, faults)
}

fn compile_with_faults(dir: &Path, c: &[u8], faults: &str) -> Command {
    write(dir, "faults.c", faults);
    fs::write(dir.join("caller.c"), c).unwrap();
    let built = Command::new("cc")
        .current_dir(dir)
        .args([
            "-std=c11", "-include", "faults.c", "caller.c", "-o", "caller",
        ])
        .status()
        .unwrap();
    assert!(built.success());
    Command::new(dir.join("caller"))
}

#[test]
fn provider_failures_reach_the_caller_through_the_library() {
    let tmp = tempfile::tempdir().unwrap();
    let status = with_faults(
        tmp.path(),
        include_str!("library/provider-errors.alu"),
        include_str!("library/provider-errors.c"),
    )
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn stdio_failures_preserve_the_prefix_cause_and_newline_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let status = with_faults(
        dir.path(),
        include_str!("library/io-errors.alu"),
        include_str!("library/io-errors.c"),
    )
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn copy_reports_the_confirmed_prefix_on_each_side_of_a_short_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    write(path, "config.toml", "");
    write(path, "app/today.log", "");
    let status = with_faults(
        path,
        include_str!("library/copy-errors.alu"),
        include_str!("library/copy-errors.c"),
    )
    .env("ALUNAN_DIR_READ_Config", managed(path))
    .env("ALUNAN_DIR_APPEND_Logs", managed(path))
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn resolved_connections_filter_addresses_and_retry_only_before_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let status = with_faults(
        path,
        include_str!("library/resolution.alu"),
        include_str!("library/resolution.c"),
    )
    .env("ALUNAN_RESOLVE", "echo.test:81")
    .env("ALUNAN_CONNECT", "[::1]:81,127.0.0.1:81")
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
    let report = String::from_utf8(ok(path, &["explain", "--host", "caller.alu"]).stdout).unwrap();
    assert!(report.contains("binding Resolve.lookup  ALUNAN_RESOLVE=hostname:port"));
    assert!(report.contains("outbound TCP slots per thread 1"));
}

#[test]
fn resolved_connection_to_checks_authority_before_the_bound_visitor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    write(path, "caller.alu", include_str!("library/authority.alu"));
    ok(path, &["build", "caller.alu", "-o", "caller"]);
    let status = Command::new("python3")
        .arg("tests/library/authority.py")
        .arg(path.join("caller"))
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
    let report = String::from_utf8(ok(path, &["explain", "--host", "caller.alu"]).stdout).unwrap();
    assert!(report.contains("binding Resolve.matches  ALUNAN_RESOLVE=hostname:port"));
    assert!(report.contains("binding Resolve.lookup  ALUNAN_RESOLVE=hostname:port"));
    assert!(report.contains("outbound TCP slots per thread 1"));
}

#[test]
fn resolution_requires_authority_and_cannot_block_a_serving_worker() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let source = r#"
use std::net::{TcpStream, Resolve, NetConnect, NetClose, NetAccept, withConnections, withResolvedConnection};
fn driver() -> Int { 0 }
fn visit(stream: &TcpStream) -> Int { 0 }
fn connectPeer() -> Unit needs Resolve, NetConnect, NetClose, Stall, Suspend {
    discard withResolvedConnection(visit);
}
fn connection(stream: &TcpStream) -> Unit needs Resolve, NetConnect, NetClose, Stall, Suspend {
    connectPeer();
}
fn main() -> Int needs Resolve, NetAccept, NetConnect, NetClose, Stall, Suspend { withConnections(driver, connection) }
"#;
    let checked = source
        .replace("withResolvedConnection", "withResolvedConnectionTo")
        .replace("To(visit)", r#"To(b"echo.test:81", visit)"#);
    for (program, reason) in [
        (
            source.to_owned(),
            "cannot block its worker on name resolution",
        ),
        (
            checked.clone(),
            "cannot block its worker on name resolution",
        ),
        (
            checked.replace("needs Resolve,", "needs"),
            "requires Resolve",
        ),
        (
            source.replace("needs Resolve,", "needs"),
            "requires Resolve",
        ),
        (
            source.replace(
                "discard withResolvedConnection(visit)",
                "discard Resolve.lookup()",
            ),
            "name resolution requires withResolvedConnection",
        ),
        (
            source.replace(
                "withResolvedConnection(visit)",
                r#"Resolve.matches(b"echo.test:81")"#,
            ),
            "name resolution requires withResolvedConnection",
        ),
    ] {
        write(path, "main.alu", &program);
        for action in ["check", "build", "run"] {
            err(path, &[action, "main.alu"], reason);
        }
    }
}

#[test]
fn tcp_setup_and_close_keep_both_causes_and_the_callback_status() {
    let tmp = tempfile::tempdir().unwrap();
    let result = with_faults(
        tmp.path(),
        include_str!("library/connection-errors.alu"),
        include_str!("library/connection-errors.c"),
    )
    .env("ALUNAN_CONNECT", "127.0.0.1:1")
    .output()
    .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"visit\nvisit\nvisit\n");
}

#[test]
fn enum_cleanup_preserves_the_completed_value_in_both_engines() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    write(path, "main.alu", include_str!("library/finish-enum.alu"));
    ok(path, &["run", "main.alu"]);
    ok(path, &["build", "main.alu", "-o", "settle"]);
    assert!(
        Command::new(path.join("settle"))
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn tcp_visitor_preserves_nominal_types_and_rejects_escaping_results() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let source = include_str!("library/connection-errors.alu");
    for (before, after, diagnostic) in [
        (
            "value != Delivery.Complete",
            "value != Stage.Reply",
            "expected Delivery, found Stage",
        ),
        (
            "-> Delivery { Delivery.Complete }",
            "-> Bytes { b\"no\" }",
            "a connection callback must return",
        ),
        (
            "-> Delivery {",
            "-> Delivery needs Panic {",
            "violates NoRaise",
        ),
        (
            "withConnection(deliver)",
            "withConnection(fraction)",
            "expected Float, found Delivery",
        ),
    ] {
        write(path, "main.alu", &source.replace(before, after));
        err(path, &["check", "main.alu"], diagnostic);
    }
}

#[test]
fn delimited_reads_retain_the_suffix_and_report_partial_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let status = with_faults(
        tmp.path(),
        include_str!("library/read-line.alu"),
        include_str!("library/read-line.c"),
    )
    .env("ALUNAN_CONNECT", "127.0.0.1:1")
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn absolute_read_deadlines_survive_buffering_and_interrupted_poll() {
    let tmp = tempfile::tempdir().unwrap();
    let status = with_faults(
        tmp.path(),
        include_str!("library/read-deadline.alu"),
        include_str!("library/read-deadline.c"),
    )
    .env("ALUNAN_CONNECT", "127.0.0.1:1")
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn tcp_deadlines_neither_expose_nor_accept_clock_ticks() {
    let tmp = tempfile::tempdir().unwrap();
    for deadline in ["ReadDeadline", "WriteDeadline"] {
        for body in [
            "fn forge() -> Limit { Limit { until: 1u64 } }",
            "fn ticks(d: &Limit) -> u64 { d.until }",
        ] {
            let src = format!("use std::net::{deadline} as Limit; {body} fn main() -> Int {{ 0 }}");
            write(tmp.path(), "clock.alu", &src);
            for action in ["check", "build", "run"] {
                err(
                    tmp.path(),
                    &[action, "clock.alu"],
                    "field `until` is private",
                );
            }
        }
    }
}

#[test]
fn tcp_write_deadlines_do_not_grant_socket_access() {
    let tmp = tempfile::tempdir().unwrap();
    for (limit, needs, diagnostic) in [
        (
            "ReadDeadline",
            "NetSend, Suspend",
            "expected a receiver from WriteDeadline, found ReadDeadline",
        ),
        (
            "WriteDeadline",
            "Suspend",
            "NetSend.writeBefore requires NetSend",
        ),
        (
            "WriteDeadline",
            "NetSend",
            "NetSend.writeBefore requires Suspend",
        ),
    ] {
        let src = format!(
            r#"
use std::net::{{TcpStream, NetSend, {limit}}};
fn send(stream: &TcpStream, limit: &{limit}) -> Unit needs {needs} {{
    discard NetSend.writeBefore(stream, limit, b"x");
}}
fn main() -> Int {{ 0 }}"#
        );
        write(tmp.path(), "send.alu", &src);
        for action in ["check", "build", "run"] {
            err(tmp.path(), &[action, "send.alu"], diagnostic);
        }
    }
}

#[test]
fn tcp_clock_failure_preserves_confirmed_bytes_and_stops_before_the_next_transfer() {
    let tmp = tempfile::tempdir().unwrap();
    let status = with_faults(
        tmp.path(),
        include_str!("library/tcp-deadlines.alu"),
        include_str!("library/tcp-deadlines.c"),
    )
    .env("ALUNAN_CONNECT", "127.0.0.1:1")
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn tcp_failures_preserve_the_prefix_and_the_cause() {
    let tmp = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let status = with_faults(
        tmp.path(),
        include_str!("library/transfer-errors.alu"),
        include_str!("library/transfer-errors.c"),
    )
    .env("ALUNAN_CONNECT", listener.local_addr().unwrap().to_string())
    .status()
    .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn shared_handler_loans_allow_other_readers_and_exclude_writers_until_return() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let source = r#"
struct Config { enabled: Bool }
effect Flags { fn enabled() -> Bool; }
handler Read(first: &Config, second: &Config) implements Flags {
    fn enabled() -> Bool { first.enabled && second.enabled }
}
fn check(c: &Config) -> Bool needs Flags {
    c.enabled && Flags.enabled()
}
fn replace(c: &mut Config) -> Bool needs Flags {
    c.enabled = false;
    Flags.enabled()
}
fn main() -> Int {
    let mut c = Config { enabled: true };
    let value = handle check(&c) with Read(&c, &c);
    c.enabled = false;
    if value && !c.enabled { 0 } else { 1 }
}
"#;
    write(path, "main.alu", source);
    ok(path, &["run", "main.alu"]);
    ok(path, &["build", "main.alu", "-o", "read"]);
    assert!(Command::new(path.join("read")).status().unwrap().success());
    for (before, after, reason) in [
        ("check(&c)", "replace(&mut c)", "already borrowed"),
        (
            "first.enabled &&",
            "first.enabled = false;",
            "requires a mutable binding",
        ),
        (
            "first.enabled &&",
            "let bad = move first;",
            "cannot move a shared receiver",
        ),
        (
            "Read(&c, &c)",
            "Read(&mut c, &c)",
            "requires a shared borrow",
        ),
        (
            "first: &Config",
            "first: &mut Config",
            "requires a mutable borrow",
        ),
        (
            "first: &Config",
            "first: &usize",
            "shared handler captures require a struct",
        ),
    ] {
        write(path, "main.alu", &source.replace(before, after));
        err(path, &["check", "main.alu"], reason);
    }
    write(
        path,
        "main.alu",
        &source
            .replace("first: &Config", "first: &mut Config")
            .replace("Read(&c, &c)", "Read(&mut c, &c)"),
    );
    err(path, &["check", "main.alu"], "cannot borrow `c` twice");
}

#[test]
fn launch_checks_only_reachable_streams_before_the_first_grant() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = r#"
        use std::fs::{PathPolicy, ReadDir};
        use std::io::{Stdout, Stderr};
        struct Config implements PathPolicy { const pattern: Bytes = b"config.toml" }
        fn unused() -> Unit needs Stderr { discard Stderr.line(b"unused"); }
        fn main(root: &ReadDir<Config>) -> Int needs Stdout {
            match Stdout.line(b"entered") { Ok(_) => 0, Err(_) => 1, }
        }
    "#;
    let mut launch = with_faults(
        dir,
        source,
        r#"
        #define _GNU_SOURCE
        #define _DARWIN_C_SOURCE
        #include <errno.h>
        #include <fcntl.h>
        #include <stdlib.h>
        #include <unistd.h>
        static int probes;
        static int inspect(int fd, int command) {
            if (fd != STDOUT_FILENO || command != F_GETFD || ++probes > 2) abort();
            if (getenv("FAIL_INSPECTION")) { errno = EIO; return -1; }
            if (probes == 1) { errno = EINTR; return -1; }
            return fcntl(fd, command);
        }
        static int acquire(const char *path, int flags) {
            if (probes != 2) abort();
            return open(path, flags);
        }
        #define fcntl inspect
        #define open acquire
    "#,
    );
    launch
        .env_clear()
        .env("ALUNAN_DIR_READ_Config", managed(dir));
    let entered = launch.output().unwrap();
    assert!(entered.status.success(), "{entered:?}");
    assert_eq!(entered.stdout, b"entered\n");
    let refused = launch.env("FAIL_INSPECTION", "1").output().unwrap();
    assert_eq!(refused.status.code(), Some(2));
    assert!(refused.stdout.is_empty());
    // The ordinary linked command needs fcntl even with no file operations.
    ok(dir, &["build", "caller.alu", "-o", "linked"]);
}

#[test]
fn closed_stdout_stays_closed_when_a_log_gets_descriptor_one() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "caller.alu",
        include_str!("library/inherited-file.alu"),
    );
    write(dir, "app/today.log", "");
    ok(dir, &["build", "caller.alu", "-o", "caller"]);
    // The directory takes descriptor zero and the log takes descriptor one.
    let status = Command::new("sh")
        .args(["-c", r#"exec "$1" <&- >&-"#, "caller"])
        .arg(dir.join("caller"))
        .env("ALUNAN_DIR_APPEND_Logs", managed(dir))
        .status()
        .unwrap();
    assert_eq!(fs::read(dir.join("app/today.log")).unwrap(), b"log");
    assert!(status.success(), "{status}");
}

#[test]
fn standard_streams_cannot_rebind_to_a_new_socket() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "caller.alu", include_str!("library/inherited.alu"));
    ok(dir, &["build", "caller.alu", "-o", "caller"]);
    let status = Command::new("python3")
        .arg("tests/library/inherited.py")
        .arg(dir.join("caller"))
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn task_output_waits_without_blocking_other_connections() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/task-output.alu");
    let early_step = source.replace(
        r#"Err(WriteError.Cancelled) => b"stop","#,
        r#"Err(WriteError.Cancelled) => { discard pairs.next(); b"stop" },"#,
    );
    write(dir, "early.alu", &early_step);
    err(dir, &["check", "early.alu"], "invalidate borrowed bytes");

    write(dir, "caller.alu", source);
    let report = String::from_utf8(ok(dir, &["explain", "--host", "caller.alu"]).stdout).unwrap();
    for service in ["Stdout", "Stderr"] {
        assert!(
            report.contains(&format!("launch {service} requires O_NONBLOCK")),
            "{report}"
        );
    }
    ok(dir, &["build", "caller.alu", "-o", "caller"]);
    let status = Command::new("python3")
        .arg("tests/library/task-output.py")
        .arg(dir.join("caller"))
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn ready_output_requires_suspend_but_no_network_authority() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = r#"use std::io::*;
        fn main() -> Unit needs Stdout { discard Stdout.writeWhenReady(b"ready"); }"#;
    write(dir, "caller.alu", source);
    err(
        dir,
        &["check", "caller.alu"],
        "Stdout.writeWhenReady requires Suspend",
    );
    write(
        dir,
        "caller.alu",
        &source.replace("needs Stdout", "needs Stdout, Suspend"),
    );
    err(
        dir,
        &["check", "--target", "wasm32-wasip2", "caller.alu"],
        "main -> Stdout.writeWhenReady",
    );
    let report = String::from_utf8(ok(dir, &["explain", "--host", "caller.alu"]).stdout).unwrap();
    assert!(report.contains("binding Stdout.writeWhenReady  inherited stdout"));
    assert!(!report.contains("binding Net") && !report.contains("requires O_NONBLOCK"));
    ok(dir, &["build", "caller.alu", "-o", "caller"]);
    assert_eq!(
        Command::new(dir.join("caller")).output().unwrap().stdout,
        b"ready"
    );
}

#[test]
fn nested_outbound_loans_are_separate_for_each_suspended_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let program = with_faults(
        path,
        include_str!("library/relay-scopes.alu"),
        include_str!("library/relay-scopes.c"),
    );
    let report = String::from_utf8(ok(path, &["explain", "--host", "caller.alu"]).stdout).unwrap();
    assert!(report.contains("binding NetConnect.open  ALUNAN_CONNECT=IPv4:port or [IPv6]:port"));
    assert!(
        report.contains("outbound TCP slots per thread 1"),
        "{report}"
    );
    assert!(
        report.contains("outbound TCP slots per connection task 2"),
        "{report}"
    );
    let status = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/library/relay-scopes.py"
        ))
        .arg(program.get_program())
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn connect_can_suspend_and_serve_cannot_reenter_the_dispatcher() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let listener = r#"
use std::net::{TcpStream, NetAccept, NetClose, withConnections};
fn driver() -> Int { 0 }
fn visitor(stream: &TcpStream) -> Unit {}
fn helper() -> Int needs NetAccept, NetClose, Stall, Suspend { withConnections(driver, visitor) }
fn nested(stream: &TcpStream) -> Unit needs NetAccept, NetClose, Stall, Suspend { discard helper(); }
fn main() -> Int needs NetAccept, NetClose, Stall, Suspend { withConnections(driver, nested) }
"#;
    let client = "use std::net::{TcpStream, NetConnect, NetClose, withConnection};
        fn visit(stream: &TcpStream) -> Int { 1 }
        fn main() -> Unit needs NetConnect, NetClose, Stall { discard withConnection(visit); }";
    for (source, reason) in [
        (client, "withConnection requires Suspend"),
        (listener, "another listener loop"),
    ] {
        write(path, "main.alu", source);
        for action in ["check", "build", "run"] {
            err(path, &[action, "main.alu"], reason);
        }
    }
}

#[test]
fn outbound_slots_follow_handler_reentry_and_reuse_sequential_storage() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let src = r#"
use std::net::{TcpStream, NetConnect, NetClose, withConnection};
effect Next { fn enter() -> Int; }
handler Stop implements Next {
    fn enter() -> Int { 0 }
}
handler Again implements Next {
    fn enter() -> Int needs NetConnect, NetClose, Stall, Suspend {
        handle attemptVisit() with Stop
    }
}
fn attemptVisit() -> Int needs NetConnect, NetClose, Stall, Suspend, Next {
    match withConnection(visit) { Ok(status) => status, Err(_) => 2, }
}
fn visit(stream: &TcpStream) -> Int needs Next {
    Next.enter()
}
fn main() -> Int needs NetConnect, NetClose, Stall, Suspend {
    let first = handle attemptVisit() with Stop;
    if first != 0 {return first;}
    handle attemptVisit() with Again
}
"#;
    for (handler, slots) in [("Stop", 1), ("Again", 2)] {
        write(
            path,
            "client.alu",
            &src.replace("with Again", &format!("with {handler}")),
        );
        let report = ok(path, &["explain", "--host", "client.alu"]);
        assert!(
            String::from_utf8(report.stdout)
                .unwrap()
                .contains(&format!("outbound TCP slots per thread {slots}"))
        );
        ok(path, &["build", "client.alu", "-o", "client"]);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let status = Command::new(path.join("client"))
            .env("ALUNAN_CONNECT", listener.local_addr().unwrap().to_string())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        listener.set_nonblocking(true).unwrap();
        for _ in 0..=slots {
            listener.accept().unwrap();
        }
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn fresh_callback_loans_survive_only_through_the_declared_result_source() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = include_str!("fresh.alu");
    write(dir, "calls.alu", src);
    ok(dir, &["run", "calls.alu"]);
    ok(dir, &["build", "calls.alu", "-o", "calls"]);
    assert!(Command::new(dir.join("calls")).status().unwrap().success());
    let stricter = src.replace(
        "touch(dest: &mut [u8])",
        "touch(dest: { b: &mut [u8] | b.len() > 0 })",
    );
    write(dir, "calls.alu", &stricter);
    err(
        dir,
        &["check", "calls.alu"],
        "callback `touch` does not match",
    );
    let saved = src
        .replace("fn<'a>(&mut [u8], &'a [u8])", "fn<'a>(&'a mut [u8], Bytes)")
        .replace("from label { label }", "from view { &view[0..view.len()] }")
        .replace("Bytes from text", "Bytes from dest");
    write(dir, "calls.alu", &saved);
    err(
        dir,
        &["check", "calls.alu"],
        "exclusive access would invalidate borrowed bytes",
    );
}

#[test]
fn restrictions_distinguish_an_event_loop_from_a_bounded_call_before_abort() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = r#"
effect Events { fn tick() -> Unit forbids Stall; }
fn run() -> Never needs Events, Abort forbids Stall {
    let mut n = 0;
    while n < 3 { Events.tick(); n += 1; }
    abort()
}
fn main() -> Unit {}
"#;
    write(dir, "events.alu", source);
    ok(dir, &["check", "events.alu"]);
    let endless = source.replace(
        "while n < 3 { Events.tick(); n += 1; }\n    abort()",
        "loop { Events.tick(); }",
    );
    write(dir, "events.alu", &endless);
    for cmd in ["check", "build", "run"] {
        err(
            dir,
            &[cmd, "events.alu"],
            "event loop violates forbids Stall",
        );
    }
    write(
        dir,
        "events.alu",
        &endless.replace("Abort forbids Stall", "Abort"),
    );
    ok(dir, &["check", "events.alu"]);
}

#[test]
fn generic_directory_opens_require_wait_and_a_target_binding_before_specialization() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for mode in ["Read", "Append"] {
        let source = format!(
            "use std::fs::{{{mode}Dir, {mode}File, OpenError, FsOpen{mode}}};
             fn open<P>(dir: &{mode}Dir<P>, path: Bytes) -> Result<{mode}File<P>, OpenError>
                 needs FsOpen{mode}<P> {{ dir.open{mode}(path) }}
             fn main() -> Unit {{}}"
        );
        write(dir, "open.alu", &source);
        ok(dir, &["check", "open.alu"]);
        let report = ok(dir, &["explain", "--host", "open.alu"]);
        assert!(!String::from_utf8_lossy(&report.stdout).contains("FsOpen"));
        for cmd in ["check", "build", "run"] {
            err(
                dir,
                &[cmd, "--target", "wasm32-wasip2", "open.alu"],
                &format!("has no binding for FsOpen{mode}"),
            );
        }
        write(
            dir,
            "open.alu",
            &source.replace("<P> { dir.", "<P> forbids Wait { dir."),
        );
        for cmd in ["check", "build", "run"] {
            err(
                dir,
                &[cmd, "open.alu"],
                "file operation violates forbids Wait",
            );
        }
    }
}

#[test]
fn restricted_cleanup_reports_the_registration_and_the_exit_that_runs_it() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let src = r#"
use alloc::*;
fn release<A>(data: Buffer<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {
    Buffer.free(move data, alloc);
}
fn validate(valid: Bool) -> Result<Unit, BoundsError> forbids Wait {
    if valid { return Ok(()); }
    Err(BoundsError)
}
fn prepare<A>(alloc: &mut Allocator<A>, valid: Bool) -> Result<Buffer<A>, BoundsError>
    needs Free<A> forbids Wait {
    let data: Buffer<A> = Buffer.empty();
    errdefer release(move data, alloc);
    validate(valid)?;
    Ok(move data)
}
fn main() -> Unit {}
"#;
    // On the only possible exit the caller receives the owner.
    write(dir, "cleanup.alu", &src.replace("validate(valid)?;", ""));
    ok(dir, &["check", "cleanup.alu"]);
    for (release, exit, reason) in [
        (
            "release",
            "validate(valid)?;",
            "release must promise forbids Wait",
        ),
        (
            "Buffer.free",
            "if !valid { return Err(BoundsError); }",
            "allocator release violates forbids Wait",
        ),
    ] {
        let program = src
            .replace("errdefer release", &format!("errdefer {release}"))
            .replace("validate(valid)?;", exit);
        write(dir, "cleanup.alu", &program);
        for cmd in ["check", "build", "run"] {
            let result = command(dir, &[cmd, "cleanup.alu"]);
            let message = String::from_utf8_lossy(&result.stderr);
            assert_eq!(result.status.code(), Some(2), "{message}");
            for label in [
                reason,
                "errdefer",
                exit,
                "this exit runs the deferred release",
            ] {
                assert!(message.contains(label), "{cmd} missing {label}: {message}");
            }
        }
    }
}

#[test]
fn stronger_restrictions_forward_without_changing_the_callback_abi() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = "fn call(cb: fn() -> Int forbids Wait) -> Int forbids Wait { cb() }
        fn pass(f: fn() -> Int forbids Wait, Suspend) -> Int forbids Wait { call(f) }
        fn zero() -> Int forbids Wait, Suspend { 0 }
        fn main() -> Int { pass(zero) }";
    write(dir, "calls.alu", src);
    ok(dir, &["build", "calls.alu", "-o", "calls"]);
    assert!(Command::new(dir.join("calls")).status().unwrap().success());
    write(
        dir,
        "calls.alu",
        "use std::io::Stdout; fn main() -> Unit needs Stdout forbids Stdout {}",
    );
    err(
        dir,
        &["check", "calls.alu"],
        "both needs and forbids Stdout",
    );
}

#[test]
fn command_status_is_range_checked_and_unix_arguments_keep_their_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let raw = std::ffi::OsStr::from_bytes(b"\xffx");
    for (status, expected) in [(-1, 2), (0, 0), (1, 1), (2, 2), (255, 255), (256, 2)] {
        let src = r#"fn main(argv: &[Bytes]) -> Int {
            if argv.len() != 3 || argv[1].len() != 0 {return 7;}
            let last = argv[2];
            if last.len() != 2 || last[0] != 255u8 || last[1] != b'x' {return 8;}
            STATUS
        }"#
        .replace("STATUS", &status.to_string());
        write(dir, "args.alu", &src);
        ok(dir, &["build", "args.alu", "-o", "args"]);
        let mut run = Command::new(env!("CARGO_BIN_EXE_alunan"));
        run.args(["run", "args.alu", "--"]);
        for mut cmd in [run, Command::new(dir.join("args"))] {
            let out = cmd.current_dir(dir).arg("").arg(raw).output().unwrap();
            assert_eq!(
                out.status.code(),
                Some(expected),
                "status {status}: {out:?}"
            );
            assert!(out.stderr.is_empty(), "{out:?}");
        }
    }
}

#[test]
fn signed_int_uses_the_target_sign_bit_and_keeps_errors_distinct() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = include_str!("library/signed-int.alu");
    let native = src
        .replace("-2147483648", "-9223372036854775808")
        .replace("2147483647", "9223372036854775807");
    write(dir, "int.alu", &native);
    ok(dir, &["run", "int.alu"]);
    ok(dir, &["build", "int.alu", "-o", "int"]);
    assert!(Command::new(dir.join("int")).status().unwrap().success());

    for (value, target, reason) in [
        ("-2147483649", "wasm32-wasip2", "does not fit Int"),
        ("2147483648", "wasm32-wasip2", "does not fit Int"),
        (
            "9223372036854775808",
            "aarch64-apple-darwin",
            "does not fit Int",
        ),
        (
            "-9223372036854775809",
            "aarch64-apple-darwin",
            "does not fit Int",
        ),
        (
            "-1 + 1",
            "aarch64-apple-darwin",
            "operator does not accept Int",
        ),
    ] {
        write(dir, "bad.alu", &format!("fn main() -> Int {{ {value} }}"));
        err(dir, &["check", "--target", target, "bad.alu"], reason);
    }
    write(
        dir,
        "bad.alu",
        "fn get(n: Int, bytes: Bytes) -> u8 {
        if n < 0 && n == -1 { return bytes[0]; } 0u8
    }",
    );
    for target in ["wasm32-wasip2", "aarch64-apple-darwin"] {
        err(
            dir,
            &["check", "--target", target, "bad.alu"],
            "cannot prove the byte index",
        );
    }
}

#[test]
fn assembled_path_still_requires_a_managed_directory_and_an_existing_regular_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    // Package imports supply the standalone fixture's policy trait and error types.
    let main = include_str!("programs/assembled-path.alu")
        .lines()
        .filter(|line| !line.starts_with("trait ") && !line.starts_with("enum "))
        .collect::<Vec<_>>()
        .join("\n");
    write(dir, "alunan.toml", &manifest("logs"));
    write(dir, "src/main.alu", &main);
    ok(dir, &["check"]);
    ok(dir, &["build", "--locked", "-o", "logs"]);
    let mut command = Command::new(dir.join("logs"));
    command
        .env_remove("ALUNAN_DIR_APPEND_Logs")
        .args(["api", "today"]);
    assert_eq!(command.output().unwrap().status.code(), Some(2));
    fs::create_dir_all(dir.join("tree/api")).unwrap();
    command.env("ALUNAN_DIR_APPEND_Logs", managed(&dir.join("tree")));
    assert_eq!(command.output().unwrap().status.code(), Some(3));
    let path = dir.join("tree/api/today.log");
    assert!(!path.exists());
    write(dir, "tree/api/other.log", "existing");
    std::os::unix::fs::symlink("other.log", &path).unwrap();
    assert_eq!(command.output().unwrap().status.code(), Some(3));
    fs::remove_file(&path).unwrap();
    write(dir, "tree/api/today.log", "existing");
    assert_eq!(command.output().unwrap().status.code(), Some(0));
    assert_eq!(fs::read(path).unwrap(), b"existing");
}

#[test]
fn record_grants_append_to_two_managed_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    // Native launch keys use the policy name. Keep the two patterns identical.
    let source = include_str!("programs/record-grants.alu");
    let (_, body) = source.split_once("type Combined").unwrap();
    let main = r#"use std::io::*;
use std::fs::*;
struct Logs implements PathPolicy { const pattern: Bytes = b"*/*.log" }
struct Audit implements PathPolicy { const pattern: Bytes = b"*/*.log" }
effects LogWriter<S> = FsOpenAppend<S>, FsAppend<S>, FsClose<S>;
type Combined"#
        .to_owned()
        + &body
            .replace("audit: &AppendDir<Logs>", "audit: &AppendDir<Audit>")
            .replace(
                "needs LogWriter {",
                "needs LogWriter<Logs>, LogWriter<Audit>, Stall {",
            )
            .replace("Logs, B>", "Audit, B>");
    write(dir, "alunan.toml", &manifest("logs"));
    write(dir, "src/main.alu", &main);
    ok(dir, &["check"]);
    ok(dir, &["build", "--locked", "-o", "logs"]);
    let run = || {
        Command::new(dir.join("logs"))
            .env("ALUNAN_DIR_APPEND_Logs", managed(&dir.join("left")))
            .env("ALUNAN_DIR_APPEND_Audit", managed(&dir.join("right")))
            .arg("event")
            .output()
            .unwrap()
            .status
            .code()
    };
    write(dir, "left/api/hits.log", "left:");
    fs::create_dir_all(dir.join("right/api")).unwrap();
    assert_eq!(run(), Some(1));
    assert_eq!(fs::read(dir.join("left/api/hits.log")).unwrap(), b"left:");
    write(dir, "right/api/hits.log", "right:");
    assert_eq!(run(), Some(0));
    for name in ["left", "right"] {
        assert_eq!(
            fs::read_to_string(dir.join(format!("{name}/api/hits.log"))).unwrap(),
            format!("{name}:event")
        );
    }
    write(dir, "src/main.alu", &main.replace("use std::fs::*;", ""));
    err(dir, &["check"], "std::fs");
}

#[test]
fn read_at_preserves_each_cursor_under_the_existing_read_grant() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/read-at.alu");
    write(dir, "alunan.toml", &manifest("store"));
    write(dir, "src/main.alu", source);
    write(dir, "first.log", "K1=value");
    write(dir, "second.log", "X2=other");
    ok(dir, &["check"]);
    let report = String::from_utf8(ok(dir, &["explain", "--host"]).stdout).unwrap();
    for method in ["read", "readAt"] {
        assert!(
            report.contains(&format!("binding FsRead.{method} ")),
            "{report}"
        );
    }
    ok(dir, &["build", "--locked", "-o", "lookup"]);
    let key = "ALUNAN_DIR_READ_Store";
    let mut lookup = Command::new(dir.join("lookup"));
    assert_eq!(lookup.env_remove(key).status().unwrap().code(), Some(2));
    lookup.env(key, managed(dir));
    assert_eq!(lookup.status().unwrap().code(), Some(0));
    fs::remove_file(dir.join("second.log")).unwrap();
    std::os::unix::fs::symlink("first.log", dir.join("second.log")).unwrap();
    assert_eq!(lookup.status().unwrap().code(), Some(23));

    write(
        dir,
        "src/main.alu",
        &source.replace(", FsRead<Store>,", ","),
    );
    err(dir, &["check"], "FsRead<Store>");
    write(dir, "src/main.alu", &source.replace("readAt, ", ""));
    err(dir, &["check"], "readAt");
}

#[test]
fn read_at_retries_interruption_and_closes_once_on_each_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "first.log", "K1=value");
    write(dir, "second.log", "X2=other");
    let mut lookup = with_faults(
        dir,
        include_str!("library/read-at.alu"),
        include_str!("library/read-at.c"),
    );
    lookup.env("ALUNAN_DIR_READ_Store", managed(dir));
    lookup.env_remove("OVERSIZE_READ");
    assert_eq!(lookup.status().unwrap().code(), Some(6));
    lookup.env("OVERSIZE_READ", "1");
    assert_eq!(lookup.status().unwrap().code(), Some(27));
}

#[test]
fn directory_launch_tracks_mode_and_policy_through_renames() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "config.toml", "selected");
    let source = include_str!("read-file.alu")
        .replace("config: &", "renamed: &")
        .replace("grant(config)", "grant(renamed)");
    write(dir, "read.alu", &source);
    let report = ok(dir, &["explain", "--host", "read.alu"]);
    let text = String::from_utf8(report.stdout).unwrap();
    assert!(
        text.contains("launch renamed ReadDir ALUNAN_DIR_READ_ConfigOnly=managed:"),
        "{text}"
    );
    assert!(text.contains("status Int in 0..=255, otherwise 2"));
    assert!(text.contains("cleanup failure maps to 2"));
    ok(dir, &["build", "read.alu", "-o", "reader"]);
    let run = Command::new(dir.join("reader"))
        .env("ALUNAN_DIR_READ_ConfigOnly", managed(dir))
        .env("ALUNAN_DIR_renamed", "managed:/missing")
        .output()
        .unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, b"selected\n");

    let src = r#"
use std::fs::{ReadDir, PathPolicy};
mod policies {
    use std::fs::PathPolicy;
    pub struct Data implements PathPolicy { const pattern: Bytes = b"a" }
}
use policies::Data as Imported;
struct Data implements PathPolicy { const pattern: Bytes = b"b" }
fn main(a: &ReadDir<Imported>, b: &ReadDir<Data>) -> Unit {}
"#;
    write(dir, "alias.alu", &src.replace(", b: &ReadDir<Data>", ""));
    let alias = ok(dir, &["explain", "--host", "alias.alu"]);
    assert!(String::from_utf8_lossy(&alias.stdout).contains("ALUNAN_DIR_READ_Data="));
    for ambiguous in [
        src.to_owned(),
        src.replace("b: &ReadDir<Data>", "b: &ReadDir<Imported>"),
    ] {
        write(dir, "bad.alu", &ambiguous);
        for cmd in ["check", "build", "run"] {
            err(
                dir,
                &[cmd, "bad.alu"],
                "a and b both request ALUNAN_DIR_READ_Data",
            );
        }
    }
}

#[test]
fn native_launch_unwinds_only_acquired_inputs_in_reverse_order() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut launch = with_faults(
        dir,
        include_str!("library/launch-order.alu"),
        include_str!("library/launch-order.c"),
    );
    launch
        .env_clear()
        .env("ALUNAN_DIR_READ_Config", managed(dir))
        .env("ALUNAN_DIR_APPEND_Logs", managed(dir));
    let check = |command: &mut Command, code, trace: &[u8]| {
        let run = command.output().unwrap();
        assert_eq!(run.status.code(), Some(code), "{run:?}");
        assert_eq!(run.stdout, trace);
    };
    check(&mut launch, 2, b"21");
    launch.env("ALUNAN_DIR_READ_Logs", managed(dir));
    check(&mut launch, 2, b"321");
    launch.env("ALUNAN_LISTEN", "127.0.0.1:8080");
    check(&mut launch, 23, b"entered\nL321");
    check(launch.env("FAIL_PROBE_CLOSE", "1"), 2, b"PL321");
    launch.env_remove("FAIL_PROBE_CLOSE");
    for rejected in ["::1:8080", "[::1%1]:8080", "[::ffff:7f00:1]:8080"] {
        check(launch.env("ALUNAN_LISTEN", rejected), 2, b"321");
    }
    launch.env("ALUNAN_LISTEN", "[::]:8080");
    check(&mut launch, 23, b"entered\nL321");
    check(launch.env("FAIL_V6ONLY", "1"), 2, b"L321");
    launch.env_remove("FAIL_V6ONLY");
    for failed in ["L", "3", "2", "1"] {
        check(launch.env("FAIL_RELEASE", failed), 2, b"entered\nL321");
    }
}

#[test]
fn directory_grants_check_literals_mode_count_and_host_refusal() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = include_str!("read-file.alu");
    write(dir, "read.alu", src);
    ok(dir, &["build", "read.alu", "-o", "read"]);
    let run = || {
        Command::new(dir.join("read"))
            .env("ALUNAN_DIR_READ_ConfigOnly", managed(dir))
            .output()
            .unwrap()
    };
    assert_eq!(
        Command::new(dir.join("read"))
            .env_remove("ALUNAN_DIR_READ_ConfigOnly")
            .status()
            .unwrap()
            .code(),
        Some(2)
    );
    assert_eq!(
        Command::new(dir.join("read"))
            .env("ALUNAN_DIR_READ_ConfigOnly", dir)
            .status()
            .unwrap()
            .code(),
        Some(2)
    );
    assert_eq!(run().status.code(), Some(1));
    write(dir, "secrets.toml", "private");
    symlink("secrets.toml", dir.join("config.toml")).unwrap();
    assert_eq!(run().status.code(), Some(1));
    fs::remove_file(dir.join("config.toml")).unwrap();
    write(dir, "config.toml", "first");
    assert_eq!(run().stdout, b"first\n");
    write(
        dir,
        "read.alu",
        &src.replace("openRead(b\"config.toml\")", "openRead(b\"secrets.toml\")"),
    );
    err(
        dir,
        &["check", "read.alu"],
        "does not match ConfigOnly.pattern",
    );
    write(
        dir,
        "read.alu",
        &src.replace("file.read(&mut into)", "file.append(b\"no\")"),
    );
    err(dir, &["check", "read.alu"], "permits only read");
    write(
        dir,
        "read.alu",
        &src.replace(
            "let result = chunk",
            "let old = &buf[0..1]; let result = chunk",
        )
        .replace("let closed =", "discard Stdout.line(old); let closed ="),
    );
    err(dir, &["check", "read.alu"], "invalidate borrowed bytes");
}

#[test]
fn hints_recheck_the_whole_graph_and_preserve_both_aliases_and_grants() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = "use std::io::*; use std::fs::*; effects Session<S, G> = FsOpenAppend<S, G>, FsAppend<S, G>, FsClose<S, G>;
    fn writeLog<S, G>(file: &mut AppendFile<S, G>, data: Bytes) -> Result<Unit, WriteError> needs Session<S, G> { file.append(data) }";
    write(dir, "hint.alu", source);
    let first = ok(dir, &["check", "hint.alu"]);
    let second = ok(dir, &["check", "hint.alu"]);
    assert_eq!(first.stderr, second.stderr);
    let hints = String::from_utf8(first.stderr).unwrap();
    assert!(
        hints.contains("use needs FsAppend<S, G>")
            && hints.contains("unused FsOpenAppend<S, G>, FsClose<S, G>"),
        "{hints}"
    );
    assert_eq!(fs::read_to_string(dir.join("hint.alu")).unwrap(), source);
    let caller = "fn call<S, G>(f: &mut AppendFile<S, G>) -> Result<Unit, WriteError> needs FsAppend<S, G> { writeLog(f, b\"x\") }";
    let narrow = source.replace("needs Session<S, G>", "needs FsAppend<S, G>");
    write(dir, "hint.alu", &format!("{source}\n{caller}"));
    err(dir, &["check", "hint.alu"], "use needs FsAppend<S, G>");
    write(dir, "hint.alu", &format!("{narrow}\n{caller}"));
    assert!(ok(dir, &["check", "hint.alu"]).stderr.is_empty());
    write(
        dir,
        "hint.alu",
        &narrow.replace("needs FsAppend<S, G>", "needs FsAppend<S>"),
    );
    let hint = ok(dir, &["check", "hint.alu"]);
    assert!(String::from_utf8_lossy(&hint.stderr).contains("use needs FsAppend<S, G>"));
}

#[test]
fn callback_substitutions_preserve_the_helpers_effect_restrictions() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = r#"
use std::io::Stdout;
fn ignore<E: NoRaise>(cb: fn() needs E) -> Unit needs E forbids Stdout {}
fn report() -> Unit needs Stdout { discard Stdout.line(b"called"); }
fn silent() -> Unit {}
fn main() -> Unit needs Stdout { ignore(silent); }
"#;
    write(dir, "calls.alu", src);
    ok(dir, &["check", "calls.alu"]);
    let forward = "fn pass<F: NoRaise>(visit: fn() needs F) -> Unit needs F { ignore(visit); }";
    for (bad, reason) in [
        (
            src.replace("ignore(silent)", "ignore(report)"),
            "ignore both needs and forbids Stdout",
        ),
        (
            format!("{src}{forward}"),
            "forwarding `visit` may require Stdout",
        ),
    ] {
        write(dir, "calls.alu", &bad);
        for cmd in ["check", "build", "run"] {
            err(dir, &[cmd, "calls.alu"], reason);
        }
    }
    for allowed in [
        forward.replace("needs F)", "needs F forbids Stdout)"),
        forward.replace("needs F {", "needs F forbids Stdout {"),
    ] {
        write(dir, "calls.alu", &format!("{src}{allowed}"));
        ok(dir, &["check", "calls.alu"]);
    }
}

#[test]
fn fixed_effects_cannot_contradict_method_or_helper_restrictions() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = r#"
use std::io::Stdout;
effects Printing = Stdout;
trait Poll<E> {
    fn tick(&self) -> Unit needs E;
    fn ready(&self) -> Bool forbids Stdout;
}
struct Clock { value: u8 }
impl Poll<{Printing}> for Clock {
    fn tick(&self) -> Unit forbids Stdout {}
    fn ready(&self) -> Bool forbids Stdout { true }
}
fn ready<E, C: Poll<E>>(c: &C) -> Bool forbids Stdout { c.ready() }
fn main() -> Unit needs Stdout {
    let c = Clock { value: 0u8 };
    discard ready(&c);
}
"#;
    write(dir, "clock.alu", source);
    ok(dir, &["check", "clock.alu"]);
    for (from, to, reason) in [
        (
            "needs E;",
            "needs E forbids Stdout;",
            "tick both needs and forbids Stdout",
        ),
        (
            "-> Bool forbids Stdout { c.",
            "-> Bool needs E forbids Stdout { c.",
            "ready both needs and forbids Stdout",
        ),
    ] {
        let conflict = source.replace(from, to);
        write(dir, "clock.alu", &conflict);
        for cmd in ["check", "build", "run"] {
            err(dir, &[cmd, "clock.alu"], reason);
        }
        write(dir, "clock.alu", &conflict.replace("{Printing}", "{}"));
        ok(dir, &["check", "clock.alu"]);
    }
}

#[test]
fn trait_effects_follow_the_receiver_through_forwarding_and_mutation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = include_str!("trait-sets.alu");
    write(dir, "writer.alu", src);
    assert_eq!(ok(dir, &["run", "writer.alu"]).stdout, b"on\n");
    ok(dir, &["build", "writer.alu", "-o", "writer"]);
    let result = Command::new(dir.join("writer")).output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"on\n");
    for (from, to, reason) in [
        ("needs E {", "{", "propagate the Writer effect parameter"),
        ("needs F {", "{", "propagate the Writer effect parameter"),
        ("writer: &mut W", "writer: &W", "mutable trait method"),
        ("let mut sink", "let sink", "mutable binding"),
        (
            "Writer<{Print}>",
            "Writer<{}>",
            "beyond the Writer contract",
        ),
        (
            "handle forward(&mut writer) with Terminal",
            "forward(&mut writer)",
            "requires Output",
        ),
        ("Writer<{Print}>", "Writer<{Panic}>", "NoRaise"),
        (
            "Writer<{}> for Quiet",
            "Writer<{Output}> for Quiet",
            "requires Output",
        ),
    ] {
        write(dir, "writer.alu", &src.replace(from, to));
        err(dir, &["check", "writer.alu"], reason);
    }
}

#[test]
fn standalone_sources_start_with_only_core() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    for (usage, required) in [
        (
            "fn main() -> Unit needs Stdout { discard Stdout.line(b\"x\"); }",
            "std::io::Stdout",
        ),
        (
            "fn main<A>(pool: &mut Allocator<A>) -> Unit {}",
            "alloc::Allocator",
        ),
    ] {
        write(path, "flat.alu", usage);
        for action in ["check", "build", "run"] {
            err(path, &[action, "flat.alu"], required);
        }
    }
    write(
        path,
        "flat.alu",
        "use std::io::*; fn main() -> Unit needs Stdout {discard Stdout.line(b\"x\");}",
    );
    assert_eq!(ok(path, &["run", "flat.alu"]).stdout, b"x\n");
}

#[test]
fn target_limits_apply_to_private_helpers_before_build_or_run() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let arm = "thumbv6m-none-eabi";
    write(
        path,
        "word.alu",
        "fn main() -> Unit {} fn n() -> usize { 4294967295 + 1 }",
    );
    ok(path, &["check", "word.alu"]);
    for cmd in ["check", "build", "run"] {
        err(
            path,
            &[cmd, "word.alu", "--target", arm],
            "cannot prove the sum fits usize",
        );
    }
    write(path, "word.alu", "fn n() -> usize { 4294967296 }");
    err(
        path,
        &["check", "--target", "wasm32-wasip2", "word.alu"],
        "4294967296 does not fit usize",
    );
    write(path, "word.alu", "fn n() -> u64 { 4294967296u64 + 1u64 }");
    ok(path, &["check", "word.alu", "--target", arm]);
    write(
        path,
        "word.alu",
        "use std::io::Stdout; fn main() -> Unit needs Stdout {discard Stdout.line(b\"x\");}",
    );
    err(
        path,
        &["check", "--target", arm, "word.alu"],
        "no binding for Stdout",
    );
    ok(path, &["check", "word.alu"]);
    err(
        path,
        &["check", "--target", arm, "--target", arm, "word.alu"],
        "repeated --target",
    );
}

#[test]
fn library_transfers_stop_at_the_boundary_and_reject_early_eof() {
    use std::{io::Write, process::Stdio};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "bytes.alu",
        r#"
use std::io::{readExact, readToEnd, writeAll, InputFailure, WriteFailure, WriteError, Stdin, Stdout};
use std::random::{Entropy, fillAll};
fn main() -> Int needs Stdin, Stdout, Entropy, Stall {
    let mut buf = [0u8;513];
    match fillAll(&mut buf) { Ok(_) => {}, Err(_) => {return 1;}, };
    match readExact(&mut buf[0..0]) { Ok(_) => {}, Err(_) => {return 1;}, };
    match readExact(&mut buf[0..3]) {
        Ok(_) => {},
        Err(InputFailure.UnexpectedEof(n)) => { if n == 2 { return 2; } return 9; },
        Err(_) => {return 3;},
    };
    match writeAll(b"") { Ok(_) => {}, Err(_) => {return 4;}, };
    match writeAll(&buf[0..3]) {
        Ok(_) => {},
        Err(WriteFailure.Uncertain(n, e)) => {
            if n != 0 { return 8; }
            match move e { WriteError.BrokenPipe => {return 7;}, _: WriteError => {return 8;}, }
        },
        Err(_) => {return 5;},
    };
    let count = match readToEnd(&mut buf[0..2]) {
        Ok(n) => n,
        Err(InputFailure.TooLong) => {return 6;},
        Err(_) => {return 9;},
    };
    match writeAll(&buf[0..count]) { Ok(_) => {}, Err(_) => {return 9;}, };
    0
}"#,
    );
    ok(dir, &["build", "bytes.alu", "-o", "bytes"]);
    for (input, code, output) in [
        ("ab", 2, ""),
        ("abc", 0, "abc"),
        ("abcd", 0, "abcd"),
        ("abcde", 0, "abcde"),
        ("abcdef", 6, "abc"),
    ] {
        let mut child = Command::new(dir.join("bytes"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let run = child.wait_with_output().unwrap();
        assert_eq!(run.status.code(), Some(code));
        assert_eq!(run.stdout, output.as_bytes());
    }
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    write(dir, "input", "abc");
    let run = Command::new(dir.join("bytes"))
        .stdin(fs::File::open(dir.join("input")).unwrap())
        .stdout(writer)
        .status()
        .unwrap();
    assert_eq!(run.code(), Some(7));
}

#[test]
fn append_sync_requires_a_grant_and_an_existing_regular_file() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = include_str!("sync-file.alu")
        .lines()
        .filter(|s| !s.starts_with("enum ") && !s.starts_with("trait "))
        .collect::<Vec<_>>()
        .join("\n")
        .replace("use std::io::*;", "use std::io::WriteError;");
    write(dir, "sync.alu", &src);
    ok(dir, &["build", "sync.alu", "-o", "save"]);
    let run = || {
        Command::new(dir.join("save"))
            .env("ALUNAN_DIR_APPEND_Logs", managed(dir))
            .status()
            .unwrap()
            .code()
    };
    assert_eq!(run(), Some(1));
    write(dir, "real/today.log", "old\n");
    symlink("real", dir.join("api")).unwrap();
    assert_eq!(run(), Some(1));
    fs::remove_file(dir.join("api")).unwrap();
    fs::rename(dir.join("real"), dir.join("api")).unwrap();
    assert_eq!(run(), Some(0));
    assert_eq!(
        fs::read(dir.join("api/today.log")).unwrap(),
        b"old\nrecord\n"
    );
    write(dir, "sync.alu", &src.replace(", FsSync<S, G>", ""));
    err(dir, &["check", "sync.alu"], "requires FsSync");
}

fn check_bus_driver(source: &str, cases: &[(String, &str)]) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "driver.alu", source);
    ok(dir, &["run", "driver.alu"]);
    ok(dir, &["build", "driver.alu", "-o", "driver"]);
    let status = Command::new(dir.join("driver")).status().unwrap();
    assert!(status.success(), "{status}");
    for (invalid, diagnostic) in cases {
        write(dir, "invalid.alu", invalid);
        for cmd in ["check", "build", "run"] {
            err(dir, &[cmd, "invalid.alu"], diagnostic);
        }
    }
}

#[test]
fn i2c_keeps_the_reply_prefix_and_skips_stop_after_arbitration_loss() {
    let source = include_str!("library/i2c.alu");
    check_bus_driver(
        source,
        &[
            (
                source.replace("needs E {", "{"),
                "propagate the I2cWriteRead effect parameter E",
            ),
            (
                source.replace(
                    "device.writeRead(",
                    "discard device.stop(); device.writeRead(",
                ),
                "I2cWriteRead has no method stop",
            ),
        ],
    );
}

#[test]
fn spi_validates_before_selection_and_retires_the_bus_after_failed_cleanup() {
    let source = include_str!("library/spi.alu");
    check_bus_driver(
        source,
        &[
            (
                source.replace("needs E {", "{"),
                "propagate the SpiTransaction effect parameter E",
            ),
            (
                source.replace(
                    "device.transaction(",
                    "discard device.select(); device.transaction(",
                ),
                "SpiTransaction has no method select",
            ),
            (
                source.replace(
                    "command(&mut bus, &mut reply)?;",
                    "let inputs = &[exchange(&reply[0..3])]; bus.transaction(inputs, &mut reply)?;",
                ),
                "invalidate borrowed bytes",
            ),
        ],
    );
}

#[test]
fn control_loop_checks_each_driver_effect_and_distinguishes_ticks_from_time() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/control.alu");
    write(dir, "control.alu", source);
    ok(dir, &["run", "control.alu"]);
    for (needs, missing) in [
        ("D, P", "Sample effect parameter A"),
        ("A, P", "Delay effect parameter D"),
        ("A, D", "Duty effect parameter P"),
    ] {
        write(
            dir,
            "invalid.alu",
            &source.replace("needs A, D, P", &format!("needs {needs}")),
        );
        for cmd in ["check", "build", "run"] {
            err(dir, &[cmd, "invalid.alu"], missing);
        }
    }
    write(dir, "wrong.alu", &source.replace("move high", "high.count"));
    err(dir, &["check", "wrong.alu"], "expected Ticks");
}

#[test]
fn serial_progress_bounds_and_drain_are_distinct() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/serial.alu");
    write(dir, "serial.alu", source);
    ok(dir, &["run", "serial.alu"]);
    ok(dir, &["build", "serial.alu", "-o", "loopback"]);
    assert!(
        Command::new(dir.join("loopback"))
            .status()
            .unwrap()
            .success()
    );
    for (invalid, diagnostic) in [
        (source.replacen("Ok(1)", "Ok(0)", 1), "required count bound"),
        (
            source.replace(
                "self.available = false;\n        Ok(1)",
                "self.available = false;\n        Ok(2)",
            ),
            "required count bound",
        ),
        (
            source.replace("Progress(data.len())", "usize"),
            "method does not match Transmit.send",
        ),
        (
            source.replace(
                "if into.len() == 0 { return Err(SerialError.Known(0, SerialFault.Device)); }",
                "",
            ),
            "cannot prove",
        ),
    ] {
        write(dir, "invalid.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(dir, &[cmd, "invalid.alu"], diagnostic);
        }
    }
}

#[test]
fn station_simulation_is_core_only_and_board_bindings_are_target_specific() {
    let dir = &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weather");
    ok(dir, &["run", "--locked", "-p", "simulation"]);
    ok(
        dir,
        &[
            "check",
            "--locked",
            "--workspace",
            "--target",
            "thumbv6m-none-eabi",
        ],
    );
    for cmd in ["check", "run", "build"] {
        err(
            dir,
            &[cmd, "--locked", "-p", "firmware"],
            "no binding for ProbeRead",
        );
    }
    let trace = ok(
        dir,
        &[
            "explain",
            "--host",
            "-p",
            "firmware",
            "--locked",
            "--target",
            "thumbv6m-none-eabi",
        ],
    );
    let text = String::from_utf8(trace.stdout).unwrap();
    for op in [
        "launch port SensorPort exclusive borrow",
        "launch lamp Lamp exclusive borrow",
        "launch line Irq0 exclusive borrow",
        "launch events Events exclusive borrow",
        "ProbeRead.sample",
        "readCode<SensorPort> -> I2cWriteRead<SensorPort>.writeRead -> ProbeWrite.request",
        "setIndicator<Lamp> -> OutputPin<Lamp>.set -> LampWrite.set at src/library/lamp.alu:",
        "OverrunAck.clear",
        "binding EventsQuery.overrun  Events 0x40000010 bit 1",
        "LineConfigure.enable at src/adr_0071_host_environments/line.alu:",
        "LineConfigure.disable",
    ] {
        assert!(text.contains(op), "{text}");
    }
    let sim = ok(dir, &["explain", "--host", "-p", "simulation", "--locked"]);
    let trace = String::from_utf8(sim.stdout).unwrap();
    assert!(trace.contains("FixedInput.read -> readCode<Script>"));
    assert!(trace.contains("RecordOutput.set -> setIndicator<Lamp> -> OutputPin<Lamp>.set"));
    assert!(trace.contains("heldLow -> InputPin<Lamp>.sample"));
    assert!(trace.contains("heldLow -> OutputState<Lamp>.latched"));
    assert!(!trace.contains("provider "));
}

#[test]
fn firmware_requires_each_device_operation_at_its_handler_installation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weather");
    for file in [
        "alunan.toml",
        "alunan.lock",
        "firmware/alunan.toml",
        "simulation/alunan.toml",
        "simulation/src/main.alu",
        "board/alunan.toml",
        "board/src/lib.alu",
        "chip-a/alunan.toml",
        "chip-a/src/lib.alu",
        "station/alunan.toml",
        "station/src/lib.alu",
    ] {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(workspace.join(file), path).unwrap();
    }
    let source = include_str!("../examples/weather/firmware/src/main.alu");
    let (handlers, entry) = source.split_once("fn main").unwrap();
    for (name, operation) in [
        ("LampWrite", "LampOutput.set"),
        ("ProbeWrite", "ProbeInput.read"),
    ] {
        let entry = entry.replace(&format!(", {name}"), "");
        write(
            dir,
            "firmware/src/main.alu",
            &format!("{handlers}fn main{entry}"),
        );
        err(
            dir,
            &[
                "check",
                "--locked",
                "-p",
                "firmware",
                "--target",
                "thumbv6m-none-eabi",
            ],
            &format!("{operation} requires {name}"),
        );
    }
}

#[test]
fn checked_library_composes_borrowed_and_owned_file_transfers() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "app/today.log", "old");
    for (name, src, count) in [
        ("records", include_str!("library/basic.alu"), 0),
        ("copy", include_str!("library/copy.alu"), 7),
    ] {
        write(dir, "libtest.alu", src);
        write(dir, "config.toml", &"x".repeat(count));
        ok(dir, &["build", "libtest.alu", "-o", name]);
        let run = Command::new(dir.join(name))
            .env("ALUNAN_DIR_APPEND_Logs", managed(dir))
            .env("ALUNAN_DIR_READ_Config", managed(dir))
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {run:?}");
    }
    assert_eq!(
        fs::read(dir.join("app/today.log")).unwrap(),
        b"oldabcdefxxxxxxx"
    );
}

#[test]
fn whole_file_read_crosses_two_full_scratch_buffers() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "config.toml", &"x".repeat(8193));
    let binary = dir.join("load");
    ok(
        Path::new("tests/packages/readall"),
        &["build", "--locked", "-o", binary.to_str().unwrap()],
    );
    let run = Command::new(binary)
        .env("ALUNAN_DIR_READ_Config", managed(dir))
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
}

#[test]
fn inline_diagnostics_point_to_the_original_qualified_call() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let line = "    pub fn first() -> usize { core::bytes::find(b\"hello\") }";
    write(
        dir,
        "bad.alu",
        &format!("mod nested {{\n{line}\n}}\nfn main() -> Unit {{}}"),
    );
    let out = command(dir, &["check", "bad.alu"]);
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(
        text.contains("bad.alu:2:31") && text.contains(line) && !text.contains("zzAlu"),
        "{text}"
    );
}

#[test]
fn duplex_bounds_propagate_only_called_methods_and_compare_repeated_sets() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = include_str!("duplex.alu");
    write(dir, "duplex.alu", src);
    let expected = b"one\ntwo\n";
    assert_eq!(ok(dir, &["run", "duplex.alu"]).stdout, expected);
    ok(dir, &["build", "duplex.alu", "-o", "duplex"]);
    let run = Command::new(dir.join("duplex")).output().unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, expected);
    let shared = src
        .replace("R, W, S, T, A", "R, W, S, A")
        .replace("B: Duplex<S, T>", "B: Duplex<S, W>")
        .replace("needs W, T", "needs W");
    for (bad, reason) in [
        (shared.clone(), "different fixed effect arguments"),
        (
            src.replace("needs R {\n    sample", "needs W {\n    sample"),
            "propagate the Duplex effect parameter R",
        ),
        (
            src.replace("both(&mut p, &mut q)", "both(&mut p, &mut p)"),
            "already borrowed",
        ),
        (
            src.replace("impl Duplex<{}, {}>", "impl Duplex<{}>"),
            "wrong number of effect arguments",
        ),
    ] {
        write(dir, "duplex.alu", &bad);
        for cmd in ["check", "build", "run"] {
            err(dir, &[cmd, "duplex.alu"], reason);
        }
    }
    write(
        dir,
        "duplex.alu",
        &shared.replace(
            "impl Duplex<{}, {}>",
            "effects Terminal = Stdout; impl Duplex<{}, {Terminal}>",
        ),
    );
    assert_eq!(ok(dir, &["run", "duplex.alu"]).stdout, expected);
}

#[test]
fn standalone_glob_resolves_library_functions_without_another_module_import() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "save.alu",
        r#"
use std::fs::*;
struct Log implements PathPolicy { const pattern: Bytes = b"data.log" }
fn main(logs: &AppendDir<Log>) -> Int
    needs FsOpenAppend<Log>, FsAppend<Log>, FsClose<Log>, Stall {
    match record(logs, b"data.log", b"saved") { Ok(_) => 0, Err(_) => 1, }
}
"#,
    );
    write(dir, "data.log", "");
    ok(dir, &["build", "save.alu", "-o", "save"]);
    assert!(
        Command::new(dir.join("save"))
            .env("ALUNAN_DIR_APPEND_Log", managed(dir))
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(fs::read(dir.join("data.log")).unwrap(), b"saved");
}

#[test]
fn wasi_profiles_reject_sockets_and_directory_grants_before_linking() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    write(path, "io.alu", include_str!("library/streams.alu"));
    write(path, "directory.alu", include_str!("library/basic.alu"));
    write(
        path,
        "socket.alu",
        "use std::net::NetConnect; fn main() -> Unit needs NetConnect {}",
    );
    for target in ["wasm32-wasip2", "wasm32-wasip3"] {
        ok(path, &["check", "io.alu", "--target", target]);
        for cmd in ["check", "build", "run"] {
            err(
                path,
                &[cmd, "socket.alu", "--target", target],
                "no binding for NetConnect",
            );
            err(
                path,
                &[cmd, "directory.alu", "--target", target],
                "no launcher",
            );
        }
    }
}

#[test]
fn the_irq_scope_requires_both_authorities_and_a_bounded_handler() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let target = "thumbv6m-none-eabi";
    let source = r#"
use std::board::chipA::{Irq0, Irq0 as Vector, Events, LineConfigure, withLine, OverrunAck};
fn handleEvent(events: &mut Events, state: &mut [u8]) -> Unit needs OverrunAck forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise {
    OverrunAck.clear(&mut events);
}
fn take(state: &mut [u8]) -> Bool forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise { true }
fn main(line: &mut Irq0, events: &mut Events) -> Unit needs LineConfigure, OverrunAck {
    let mut state = [0u8; 1];
    discard withLine(&mut line, &mut events, &mut state, handleEvent, take);
}
"#;
    write(path, "irq.alu", source);
    ok(path, &["check", "irq.alu", "--target", target]);
    for (invalid, diagnostic) in [
        (
            source.replace("main(line:", "main(also: &mut Vector, line:"),
            "only one Irq0",
        ),
        (
            source.replace("main(line:", "main(also: &mut Events, line:"),
            "only one Events",
        ),
        (
            source.replace("clear(&mut events)", "clear()"),
            "OverrunAck.clear expects 1 argument",
        ),
        (
            source.replace("needs LineConfigure, OverrunAck", "needs LineConfigure"),
            "requires OverrunAck",
        ),
        (
            source.replace("needs LineConfigure, OverrunAck", "needs OverrunAck"),
            "requires LineConfigure",
        ),
        (
            source.replacen("forbids Wait, Suspend", "forbids Suspend", 1),
            "forbids Wait",
        ),
        (
            source.replace(
                "let mut state",
                "LineConfigure.enable(&mut line); let mut state",
            ),
            "only the scoped withLine provider",
        ),
    ] {
        write(path, "irq.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(path, &[cmd, "irq.alu", "--target", target], diagnostic);
        }
    }
}

#[test]
fn irq_handler_cannot_borrow_a_foreground_service_even_with_the_required_promises() {
    let dir = tempfile::tempdir().unwrap();
    let src = r#"
use std::board::chipA::{Irq0, Events, LineConfigure, withLine};
effect Sink {
    fn save() -> Unit forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise;
}
handler Foreground(bytes: &mut [u8]) implements Sink {
    fn save() -> Unit forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise {
        if bytes.len() > 0 { bytes[0] = 1u8; }
    }
}
fn handleEvent(events: &mut Events, state: &mut [u8]) -> Unit needs Sink forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise {
    Sink.save();
}
fn take(state: &mut [u8]) -> Bool forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise { true }
fn main(line: &mut Irq0, events: &mut Events) -> Unit needs LineConfigure {
    let mut extra = [0u8; 1];
    let mut state = [0u8; 1];
    discard handle withLine(&mut line, &mut events, &mut state, handleEvent, take) with Foreground(&mut extra);
}
"#;
    write(dir.path(), "irq.alu", src);
    for cmd in ["check", "build", "run"] {
        err(
            dir.path(),
            &[cmd, "irq.alu", "--target", "thumbv6m-none-eabi"],
            "foreground service",
        );
    }
}

#[test]
fn scoped_callback_inputs_survive_forwarding_and_repeated_calls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let src = include_str!("bind.alu");
    write(path, "bind.alu", src);
    let expected =
        b"first\nfirst\nsecond\nsecond\nliteral\nliteral\nmiddle\nmiddle\naa\naa\naa\nzaxa\n";
    assert_eq!(ok(path, &["run", "bind.alu"]).stdout, expected);
    ok(path, &["build", "bind.alu", "-o", "bound"]);
    let run = Command::new(path.join("bound")).output().unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, expected);
    for (invalid, diagnostic) in [
        (
            src.replace("bind(marked, current, label)", "bind(marked, index, label)"),
            "bind needs an immutable input",
        ),
        (
            src.replace("bind(marked, current, label)", "bind(marked, true, label)"),
            "expected usize",
        ),
        (
            src.replace(
                "fn emit(data: Bytes) -> Unit needs Stdout",
                "fn emit(data: Bytes) -> Unit",
            ),
            "requires Stdout",
        ),
        (
            src.replace("data: Bytes, yes", "data: Bool, yes")
                .replace("Stdout.line(data)", "Stdout.line(b\"a\")"),
            "expected Bool",
        ),
    ] {
        write(path, "bind.alu", &invalid);
        err(path, &["check", "bind.alu"], diagnostic);
    }
}

#[test]
fn websocket_senders_require_a_validated_frame_with_a_live_payload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/websocket");
    write(
        path,
        "alunan.toml",
        &format!(
            "{}[dependencies]\nwebsocket={{path={:?}}}",
            manifest("sender"),
            library
        ),
    );
    write(
        path,
        "src/main.alu",
        include_str!("library/websocket-frames.alu"),
    );
    ok(path, &["run"]);
    ok(path, &["build", "--locked", "-o", "sender"]);
    assert!(
        Command::new(path.join("sender"))
            .status()
            .unwrap()
            .success()
    );

    for (body, reason) in [
        (
            r#"let forged = UpgradeRequest { host: b"", path: b"bad" };"#,
            "private",
        ),
        (
            r#"let forged = Frame { opcode: Opcode.Continuation, data: b"" };"#,
            "private",
        ),
        (
            r#"let forged = Message { opcode: Opcode.Text, data: b"\xff" };"#,
            "private",
        ),
        (
            r#"let mut close = CloseCode.Normal.frame(); close.data = b"x";"#,
            "private",
        ),
        (
            "let mut buf = [1u8; 2]; let msg = binaryMessage(&buf[0..2]);
          let frame = msg.frame(); buf[0] = 2u8; discard frame.data();",
            "invalidate borrowed bytes",
        ),
    ] {
        write(
            path,
            "src/main.alu",
            &format!("use websocket::*; fn main() -> Unit {{ {body} }}"),
        );
        for cmd in ["check", "build", "run"] {
            err(path, &[cmd, "--locked"], reason);
        }
    }

    for field in ["host", "path"] {
        let source = r#"
            use websocket::{upgradeRequest, UpgradeRequest};
            fn inspect(request: &UpgradeRequest) -> Unit {}
            fn main() -> Unit {
                let mut host = [b'h'; 1];
                let mut path = [b'/'; 1];
                let request = match upgradeRequest(&host[0..1], &path[0..1]) {
                    Ok(valid) => move valid,
                    Err(_) => { return (); },
                };
                FIELD[0] = b'#';
                inspect(&request);
            }
        "#;
        write(path, "src/main.alu", &source.replace("FIELD", field));
        for cmd in ["check", "build", "run"] {
            err(path, &[cmd, "--locked"], "invalidate borrowed bytes");
        }
    }
}

#[test]
fn scoped_callbacks_borrow_records_and_their_byte_views() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let src = include_str!("bind-record.alu");
    write(path, "main.alu", src);
    ok(path, &["run", "main.alu"]);
    ok(path, &["build", "main.alu", "-o", "bound"]);
    assert!(Command::new(path.join("bound")).status().unwrap().success());

    for (invalid, reason) in [
        (
            src.replace("update(&mut other", "update(&mut message"),
            "already borrowed",
        ),
        (
            src.replace(
                "target: &mut Message, action: fn(usize) -> Bool",
                "action: fn(usize) -> Bool, target: &mut Message",
            )
            .replace(
                "update(&mut other, bind(read, &message))",
                "update(bind(read, &message), &mut message)",
            ),
            "already borrowed",
        ),
        (
            "use alloc::*;
             struct Packet<A> { data: Buffer<A> }
             fn read(packet: &Packet, index: usize) -> Bool { true }
             fn invoke(action: fn(usize) -> Bool) -> Bool { action(0) }
             fn forward(packet: &Packet) -> Bool { invoke(bind(read, packet)) }
             fn main() -> Unit {}"
                .to_owned(),
            "record that owns resources",
        ),
        (src.replace("2..4", "1..4"), "invalidate borrowed bytes"),
        (
            src.replace("if !visit", "buf[0] = b'z'; if !visit"),
            "invalidate borrowed bytes",
        ),
        (
            src.replace("fn read(message: &Message", "fn read(message: &mut Message"),
            "shared record",
        ),
        (
            src.replace("bind(read, &message)", "bind(read, message)"),
            "borrow the struct",
        ),
    ] {
        write(path, "main.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(path, &[cmd, "main.alu"], reason);
        }
    }
}

#[test]
fn connection_operations_require_a_driver_on_every_path() {
    let dir = tempfile::tempdir().unwrap();
    let src = "use std::net::{TcpStream, withConnections, NetAccept, NetClose};
        fn step() -> Int needs NetAccept, Stall, Suspend {
            NetAccept.resume(0, 1);
            0
        }
        fn driver() -> Int needs NetAccept, Stall, Suspend { step() }
        fn connection(stream: &TcpStream) -> Unit {}
        fn main() -> Int needs NetAccept, NetClose, Stall, Suspend {
            withConnections(driver, connection)
        }";
    write(dir.path(), "main.alu", src);
    ok(dir.path(), &["check", "main.alu"]);
    for outside in ["step()", "driver()"] {
        let invalid = src.replace(
            "withConnections(driver, connection)",
            &format!("if {outside} == 0 {{ return 1; }} withConnections(driver, connection)"),
        );
        write(dir.path(), "main.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(
                dir.path(),
                &[cmd, "main.alu"],
                "require a withConnections driver",
            );
        }
    }
}

#[test]
fn connection_driver_cannot_use_ambient_output() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "main.alu",
        r#"use std::net::{TcpStream, withConnections, NetAccept, NetClose};
           use std::io::Stdout;
           fn driver() -> Int needs Stdout { discard Stdout.line(b"driver"); 0 }
           fn connection(stream: &TcpStream) -> Unit {}
           fn main() -> Int needs NetAccept, NetClose, Stall, Suspend, Stdout {
               withConnections(driver, connection)
           }"#,
    );
    for cmd in ["check", "build", "run"] {
        err(dir.path(), &[cmd, "main.alu"], "connection drivers require");
    }
}

#[test]
fn callback_record_loans_cannot_cross_workers_or_concurrent_connections() {
    let dir = tempfile::tempdir().unwrap();
    for program in [
        "use std::thread::{Threads, parallel};
         fn worker(s: &Settings, index: usize, total: usize) -> Int { 0 }
         fn main() -> Int needs Threads, Stall {
             let s = Settings { live: true };
             parallel(bind(worker, &s))
         }",
        "use std::net::{TcpStream, withConnections, NetAccept, NetClose};
         fn driver(s: &Settings) -> Int { 0 }
         fn connection(stream: &TcpStream) -> Unit {}
         fn main() -> Int needs NetAccept, NetClose, Stall, Suspend {
             let s = Settings { live: true };
             withConnections(bind(driver, &s), connection)
         }",
        "use std::net::{TcpStream, withConnections, NetAccept, NetClose};
         fn driver() -> Int { 0 }
         fn connection(s: &Settings, stream: &TcpStream) -> Unit {}
         fn main() -> Int needs NetAccept, NetClose, Stall, Suspend {
             let s = Settings { live: true };
             withConnections(driver, bind(connection, &s))
         }",
    ] {
        write(
            dir.path(),
            "main.alu",
            &format!("struct Settings {{ live: Bool }}\n{program}"),
        );
        for cmd in ["check", "build", "run"] {
            err(
                dir.path(),
                &[cmd, "main.alu"],
                "require an unbound callback",
            );
        }
    }
}

#[test]
fn callback_views_stay_live_across_branches_loops_and_exclusive_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let src = include_str!("bind.alu");
    let call = "visit(&mut buf[2..4], bind(write, alias));";
    for edit in [
        call.replace("&mut buf[2..4]", "&mut buf"),
        call.replace("2..4", "1..4"),
        format!("if alias.len() > 0 {{ buf[0] = b'q'; }} {call}"),
        format!("let mut i = 0; while i < 2 {{ {call} buf[0] = b'q'; i += 1; }}"),
    ] {
        write(dir.path(), "bind.alu", &src.replace(call, &edit));
        for cmd in ["check", "build", "run"] {
            err(dir.path(), &[cmd, "bind.alu"], "invalidate borrowed bytes");
        }
    }
}

#[test]
fn socket_loans_require_the_provider_and_explicit_suspension() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let prefix = "use std::net::{TcpStream as Loan, NetReceive, NetSend, NetClose};";
    for (action, diagnostic) in [
        (
            "fn fake() -> Unit { let socket = Loan { slot: 1 }; }",
            "private",
        ),
        (
            "fn inspect(socket: &Loan) -> usize { socket.slot }",
            "private",
        ),
        (
            "fn escape(socket: &Loan) -> Loan { move socket }",
            "cannot move a shared receiver",
        ),
        (
            "fn send(socket: &Loan) -> Unit needs NetSend { discard NetSend.write(socket,b\"x\"); }",
            "requires Suspend",
        ),
        (
            "fn wait(socket: &Loan) -> Unit needs NetReceive forbids Suspend { discard NetReceive.wait(socket); }",
            "requires Suspend",
        ),
        (
            "use std::net::ReadDeadline;
             fn read(socket: &Loan, limit: &ReadDeadline, data: &mut [u8]) -> Unit needs NetReceive {
                 discard NetReceive.readUntilBefore(socket, limit, 10u8, &mut data);
             }",
            "readUntilBefore requires Suspend",
        ),
        (
            "use std::net::ReadDeadline;
             fn read(socket: &Loan, limit: &ReadDeadline, data: &mut [u8]) -> Unit needs Suspend {
                 discard NetReceive.readUntilBefore(socket, limit, 10u8, &mut data);
             }",
            "readUntilBefore requires NetReceive",
        ),
        (
            "fn release(socket: &Loan) -> Unit needs NetClose { discard NetClose.close(socket); }",
            "require withConnections or withConnection",
        ),
    ] {
        write(
            path,
            "loan.alu",
            &format!("{prefix} {action} fn main() -> Unit {{}}"),
        );
        for cmd in ["check", "build", "run"] {
            err(path, &[cmd, "loan.alu"], diagnostic);
        }
    }
}

#[test]
fn chip_launch_lends_each_device_once_and_preserves_the_provider_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let imports = "use std::board::chipA::{SensorPort, SensorPort as Bus, Lamp, LampWrite, ProbeRead, ProbeWrite};";
    let arm = "thumbv6m-none-eabi";
    for (source, reason) in [
        (
            "fn main(a: &mut SensorPort, b: &mut Bus) -> Unit {}",
            "only one SensorPort",
        ),
        (
            "fn main(a: &mut Lamp, b: &mut Lamp) -> Unit {}",
            "only one Lamp",
        ),
        (
            "fn main(port: &SensorPort) -> Unit {}",
            "must borrow the device as &mut SensorPort",
        ),
        (
            "fn main(lamp: Lamp) -> Unit {}",
            "must borrow the device as &mut Lamp",
        ),
        (
            "struct Imitation { lost: Bool } fn main(port: &mut Imitation) -> Unit {}",
            "requests an application record",
        ),
        (
            "fn main() -> Unit { let port = SensorPort { lost: false }; }",
            "field `lost` is private",
        ),
        (
            "fn main() -> Unit { let lamp = Lamp { reserved: () }; }",
            "field `reserved` is private",
        ),
        (
            "fn main(port: &mut Bus) -> Unit { port.lost = false; }",
            "field `lost` is private",
        ),
        (
            "fn main(port: &mut Bus) -> Unit needs ProbeRead { discard ProbeRead.sample(&mut port); }",
            "complete controller transaction",
        ),
        (
            "fn main(port: &mut Bus) -> Unit needs ProbeWrite { discard ProbeWrite.request(&mut port); }",
            "complete controller transaction",
        ),
        (
            "fn main() -> Unit needs LampWrite { discard LampWrite.set(true); }",
            "expects 2 arguments",
        ),
        (
            "use std::hal::gpio::InputPin;
             fn main(pin: &mut Lamp) -> Unit needs LampWrite { discard pin.sample(); }",
            "Lamp has no method sample",
        ),
        (
            "use std::hal::gpio::OutputState;
             fn main(pin: &mut Lamp) -> Unit needs LampWrite { discard pin.latched(); }",
            "Lamp has no method latched",
        ),
        (
            "effect First { fn hit() -> Unit; }
             effect Second { fn hit() -> Unit; }
             handler One(a: &mut SensorPort) implements First { fn hit() -> Unit {} }
             handler Two(b: &mut Bus) implements Second { fn hit() -> Unit {} }
             fn both() -> Unit needs First, Second { First.hit(); Second.hit(); }
             fn main(port: &mut Bus) -> Unit {
                 handle (handle both() with One(&mut port)) with Two(&mut port)
             }",
            "`port` is already borrowed",
        ),
        (
            "fn both(a: &mut Lamp, b: &mut Lamp) -> Unit {}
          fn main(lamp: &mut Lamp) -> Unit { both(&mut lamp, &mut lamp); }",
            "already borrowed",
        ),
    ] {
        write(path, "chip.alu", &format!("{imports}\n{source}"));
        for cmd in ["check", "build", "run"] {
            err(path, &[cmd, "--target", arm, "chip.alu"], reason);
        }
    }
    write(
        path,
        "chip.alu",
        &format!("{imports}\nfn main(port: &mut Bus) -> Unit {{}}"),
    );
    ok(path, &["check", "--target", arm, "chip.alu"]);
    for cmd in ["check", "build", "run"] {
        err(path, &[cmd, "chip.alu"], "no launcher");
        err(
            path,
            &[cmd, "--target", "wasm32-wasip2", "chip.alu"],
            "no launcher",
        );
    }
}

#[test]
fn endpoint_methods_preserve_loans_and_the_full_declared_permission_set() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let program = r#"
use std::hal::i2c::{BusError, I2cWriteRead};
use std::io::{Stdin, Stdout};
struct Port { enabled: Bool }
impl I2cWriteRead<{Stdin, Stdout}> for Port {
    fn writeRead(&mut self, command: Bytes, into: &mut [u8]) -> Result<Unit, BusError> needs Stdin {
        match Stdin.read(&mut into) { Ok(_) => Ok(()), Err(_) => Err(BusError.Unavailable), }
    }
}
fn readCode<E,D:I2cWriteRead<E>>(port: &mut D) -> Result<u8, BusError> needs E {
    let mut reply = [0u8;1];
    port.writeRead(b"\x01", &mut reply)?;
    Ok(reply[0])
}
fn main() -> Unit needs Stdin, Stdout {
    let mut port = Port { enabled: true };
    discard readCode(&mut port);
}
"#;
    let args = ["check", "--target", "aarch64-apple-darwin", "port.alu"];
    write(path, "port.alu", program);
    ok(path, &args);
    for (invalid, error) in [
        (
            program.replace("needs Stdin, Stdout", "needs Stdin"),
            "readCode requires Stdout",
        ),
        (
            program.replace(r#"b"\x01""#, "&reply[0..1]"),
            "already borrowed",
        ),
        (
            program.replace("I2cWriteRead<{Stdin, Stdout}>", "I2cWriteRead<{}>"),
            "Stdin",
        ),
    ] {
        write(path, "port.alu", &invalid);
        for cmd in ["check", "build", "run"] {
            err(
                path,
                &[cmd, "--target", "aarch64-apple-darwin", "port.alu"],
                error,
            );
        }
    }
}

#[test]
fn core_codecs_use_no_host_services_and_agree_in_both_engines() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    write(path, "codec.alu", include_str!("library/codecs.alu"));
    let report = ok(path, &["explain", "--host", "codec.alu"]);
    let text = String::from_utf8(report.stdout).unwrap();
    assert!(text.contains("xorCycle at src/library/bytes.alu"), "{text}");
    assert!(!text.contains("provider "), "{text}");
    ok(path, &["run", "codec.alu"]);
    ok(path, &["build", "codec.alu", "-o", "codec"]);
    assert!(Command::new(path.join("codec")).status().unwrap().success());
}

#[test]
fn mutable_slice_limits_and_shift_widths_survive_cached_target_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let src = r#"
fn store(dest: { b: &mut [u8] | b.len() == 2 }, value: usize) -> Unit {
    dest[0] = lowByte(shiftRight(value, 8));
    dest[1] = lowByte(value);
}
fn main() -> Int {
    let mut buf = [0u8; 3];
    store(&mut buf[1..3], 0xABCD);
    if buf[1] == 0xabu8 && buf[2] == 0xcdu8 { return 0; }
    1
}
"#;
    write(path, "test.alu", src);
    ok(path, &["run", "test.alu"]);
    let bad = src.replace("[1..3]", "[1..2]");
    write(path, "test.alu", &bad);
    for cmd in ["check", "build", "run"] {
        err(path, &[cmd, "test.alu"], "required count bound");
    }
    write(path, "test.alu", &src.replace("value, 8", "value, 32"));
    for _ in 0..2 {
        ok(path, &["check", "test.alu"]);
        err(
            path,
            &["check", "--target", "wasm32-wasip2", "test.alu"],
            "shift count",
        );
    }
}

#[test]
fn targets_report_missing_executables_without_running_tools() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let isolated = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_alunan"))
            .current_dir(path)
            .env("PATH", path)
            .args(args)
            .output()
            .unwrap()
    };
    write(path, "zig", "#!/bin/sh\n: > probe\n");
    fs::create_dir(path.join("wasm-tools")).unwrap();
    write(path, "wasmtime", "#!/bin/sh\n: > probe\n");
    fs::set_permissions(path.join("wasmtime"), fs::Permissions::from_mode(0o755)).unwrap();
    let listed = isolated(&["targets"]);
    assert!(listed.status.success());
    let text = String::from_utf8(listed.stdout).unwrap();
    assert_eq!(text.matches("native default").count(), 1);
    let wasi = text
        .lines()
        .find(|line| line.starts_with("wasm32-wasip3 "))
        .unwrap();
    assert!(
        wasi.contains("run (wasmtime)") && wasi.ends_with("missing from PATH: zig, wasm-tools"),
        "{wasi}"
    );
    let thumb = text
        .lines()
        .find(|line| line.starts_with("thumbv6m-none-eabi "))
        .unwrap();
    assert!(
        thumb.contains("no runner")
            && thumb.ends_with(
                "missing from PATH: zig, alunan-opt, mlir-translate, llvm-link, opt, llc"
            ),
        "{thumb}"
    );
    assert!(!path.join("probe").exists());

    write(path, "app.alu", "fn main() -> Unit {}");
    let target = "x86_64-unknown-linux-gnu";
    assert!(
        isolated(&["check", "app.alu", "--target", target])
            .status
            .success()
    );
    let build = isolated(&["build", "app.alu", "--target", target]);
    let message = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(2));
    assert!(
        message.contains(target) && message.contains("zig"),
        "{message}"
    );
    let run = isolated(&["run", "app.alu", "--target", "thumbv6m-none-eabi"]);
    assert_eq!(run.status.code(), Some(2));
    assert!(
        String::from_utf8(run.stderr)
            .unwrap()
            .contains("no compatible runner")
    );
}

#[test]
fn selected_dependencies_need_compatible_bindings_even_outside_the_entry_graph() {
    let tmp = setup();
    let dir = tmp.path();
    let target = "thumbv6m-none-eabi";
    let lib = "shared/src/inner.alu";
    let portable = r#"
use std::io::WriteFailure;
pub struct Boxed { n: usize }
pub fn value() -> Bool { true }
effect Display { fn show() -> Unit; }
fn report() -> Unit needs Display { Display.show(); }
"#;
    write(dir, lib, portable);
    ok(dir, &["check", "-p", "app", "--target", target]);
    for (imports, call, chain) in [
        (
            "use std::io::Stdout;",
            "Stdout.line(b\"ready\")",
            "trace -> Stdout.line",
        ),
        (
            "use std::io::{Stdout, writeAll};",
            "writeAll(b\"ready\")",
            "trace -> writeAll -> Direct.write -> Stdout.write",
        ),
    ] {
        write(
            dir,
            lib,
            &format!(
                "{imports}\n{portable}\nfn trace() -> Unit needs Stdout, Stall {{ discard {call}; }}"
            ),
        );
        let report = ok(dir, &["explain", "--host", "--locked", "-p", "app"]);
        let report = String::from_utf8(report.stdout).unwrap();
        assert!(
            !report.contains("Stdout") && !report.contains("provider "),
            "{report}"
        );
        for cmd in ["check", "build", "run"] {
            err(
                dir,
                &[cmd, "--locked", "-p", "app", "--target", target],
                chain,
            );
        }
        err(
            dir,
            &["check", "--locked", "-p", "shared", "--target", target],
            chain,
        );
        ok(
            dir,
            &[
                "check",
                "--locked",
                "-p",
                "app",
                "--target",
                "wasm32-wasip2",
            ],
        );
    }
}

#[test]
fn local_arena_operations_are_visible_without_a_host_grant() {
    let dir = tempfile::tempdir().unwrap();
    let src = r#"
use alloc::*;
fn main() -> Int needs Alloc, Free, Reset {
    let mut pool = Arena.fixed(8);
    pool.reset();
    with allocator(pool) as scratch<S> {
        match String.concat(&["ok"], scratch) {
            Ok(text) => -> Int {
                defer String.free(move text, scratch);
                0
            },
            Err(_) => 1,
        }
    }
}
"#;
    write(dir.path(), "local.alu", src);
    for target in [
        "aarch64-apple-darwin",
        "wasm32-wasip2",
        "thumbv6m-none-eabi",
    ] {
        let result = ok(
            dir.path(),
            &["explain", "--host", "local.alu", "--target", target],
        );
        let report = String::from_utf8(result.stdout).unwrap();
        for op in ["Alloc", "Free", "Reset"] {
            assert!(
                report.contains(&format!("request main -> {op} at")),
                "{report}"
            );
        }
        assert!(
            !report.contains("provider ") && !report.contains("binding "),
            "{report}"
        );
    }
}

#[test]
fn unavailable_bindings_point_at_the_same_operation_for_every_command() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    write(
        path,
        "app.alu",
        r#"use std::io::Stdout;
fn render() -> Unit needs Stdout {
    discard Stdout.line(b"ready");
}
fn main() -> Unit needs Stdout { render(); }"#,
    );
    write(path, "fs.alu", include_str!("read-file.alu"));
    for (file, chain, site) in [
        (
            "app.alu",
            "main -> render -> Stdout.line",
            "Stdout.line(b\"ready\")",
        ),
        (
            "fs.alu",
            "main -> FsOpenRead",
            "dir.openRead(b\"config.toml\")",
        ),
    ] {
        let mut previous = None;
        for cmd in ["check", "build", "run"] {
            let out = command(path, &[cmd, file, "--target", "thumbv6m-none-eabi"]);
            assert_eq!(out.status.code(), Some(2));
            let message = String::from_utf8(out.stderr).unwrap();
            assert!(
                message.contains(chain) && message.contains(site) && message.contains(file),
                "{message}"
            );
            if let Some(first) = &previous {
                assert_eq!(first, &message);
            }
            previous = Some(message);
        }
    }
}

#[test]
fn managed_directory_reports_lookup_failures_without_creating_a_file() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "caller.alu", include_str!("library/file-errors.alu"));
    ok(dir, &["build", "caller.alu", "-o", "caller"]);
    let run = |name: &str| {
        Command::new(dir.join("caller"))
            .env("ALUNAN_DIR_APPEND_Logs", managed(dir))
            .arg(name)
            .status()
            .unwrap()
            .code()
    };
    write(dir, "api/today.log", "old");
    write(dir, "file", "");
    assert_eq!(run("api/missing.log"), Some(10));
    assert!(!dir.join("api/missing.log").exists());
    assert_eq!(run("api/private.txt"), Some(11));
    assert_eq!(run("file/today.log"), Some(12));
    assert_eq!(run(&format!("api/{}.log", "a".repeat(4096))), Some(13));
    fs::create_dir(dir.join("api/dir.log")).unwrap();
    assert_eq!(run("api/dir.log"), Some(14));
    symlink("api", dir.join("link")).unwrap();
    symlink("today.log", dir.join("api/alias.log")).unwrap();
    assert_eq!(run("link/today.log"), Some(11));
    assert_eq!(run("api/alias.log"), Some(11));
    assert_eq!(run("api/today.log"), Some(0));
    assert_eq!(fs::read(dir.join("api/today.log")).unwrap(), b"oldrecord\n");
}

#[test]
fn interrupted_file_close_keeps_work_and_cleanup_and_never_retries_the_number() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let run = with_faults(
        dir,
        include_str!("library/file-errors.alu"),
        include_str!("library/file-errors.c"),
    );
    let status = Command::new("sh")
        .arg("tests/library/file-errors.sh")
        .arg(run.get_program())
        .status()
        .unwrap();
    assert!(status.success());

    let c = ok(Path::new("tests/packages/readall"), &["dump-c", "--locked"]);
    let mut read = compile_with_faults(dir, &c.stdout, include_str!("library/file-errors.c"));
    write(dir, "config.toml", &"x".repeat(8193));
    assert_eq!(
        read.env("ALUNAN_DIR_READ_Config", managed(dir))
            .status()
            .unwrap()
            .code(),
        Some(3)
    );
    assert_eq!(
        read.env("FAIL_GROWTH", "1").status().unwrap().code(),
        Some(6)
    );
}

#[test]
fn implementations_use_the_defining_crates_through_reexports_and_aliases() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "alunan.toml", &manifest("ownership"));
    write(
        dir,
        "src/lib.alu",
        r#"
mod definitions {
    pub trait Show { fn code(&self) -> Int; }
    pub struct Value { pub n: Int }
}
pub use definitions::{Show, Value};
"#,
    );
    let imports = "use ownership::{Show, Value as Foreign}; type Local = Foreign;";
    for (header, expected) in [
        (
            "impl Show for Foreign",
            "requires a local trait or a local struct",
        ),
        (
            "impl Show for Local",
            "requires a local trait or a local struct",
        ),
        (
            "impl Local",
            "inherent methods belong to the crate defining",
        ),
    ] {
        write(
            dir,
            "src/main.alu",
            &format!(
                "{imports} {header} {{ fn code(&self) -> Int {{ 42 }} }} fn main() -> Unit {{}}"
            ),
        );
        for cmd in ["check", "build", "run"] {
            let out = command(dir, &[cmd, "--bin", "ownership"]);
            let message = String::from_utf8(out.stderr).unwrap();
            assert_eq!(out.status.code(), Some(2), "{cmd} {header}: {message}");
            assert!(
                message.contains(expected)
                    && message.contains("lib.alu")
                    && message.contains("main.alu")
                    && !message.contains("zzAlu"),
                "{message}"
            );
        }
    }
    let legal = r#"
mod local {
    pub struct Number { pub n: Int }
    pub trait Inspect { fn inspect(&self) -> Int; }
}
mod implementations {
    use crate::local::{Number, Inspect};
    use ownership::{Value, Show};
    impl Number { fn two(&self) -> Int { 2 } }
    impl Show for Number { fn code(&self) -> Int { 2 } }
    impl Inspect for Value { fn inspect(&self) -> Int { 3 } }
}
fn main() -> Unit {}
"#;
    write(dir, "src/main.alu", legal);
    ok(dir, &["check"]);
    write(
        dir,
        "src/main.alu",
        &format!(
            "{legal} use local::Number; use ownership::Show; type Alias = Number; impl Show for Alias {{ fn code(&self) -> Int {{ 7 }} }}"
        ),
    );
    err(dir, &["check"], "already implements Show");
}

#[test]
fn methods_and_fields_obey_their_own_module_scopes() {
    let tmp = setup();
    let dir = tmp.path();
    let api = r#"
mod issuing {
    pub struct Boxed { n: Int }
    impl Boxed {
        fn hidden(&self) -> Int { self.n }
    }
    pub fn issue() -> Boxed { Boxed { n: 0 } }
}
pub use issuing::{Boxed, issue};
"#;
    write(dir, "shared/src/lib.alu", api);
    let main = "use api::{Boxed as Token, issue}; type Pass = Token;
        fn main() -> Int { let x = issue(); x.hidden() }";
    write(dir, "app/src/main.alu", main);
    for cmd in ["check", "build", "run"] {
        err(dir, &[cmd, "-p", "app"], "method `hidden` is private");
    }
    let scoped = r#"
mod issuing {
    pub struct Boxed { pub(super) n: Int, pub(crate) m: Int }
    impl Boxed {
        fn hidden(&self) -> Int { self.n }
        pub fn read(&self) -> Int { self.hidden() }
        pub(crate) fn sibling(&self) -> Int { self.m }
    }
    mod nested {
        use super::Boxed;
        impl Boxed {
            pub(in crate::issuing) fn child(&self) -> Int { self.hidden() }
        }
        pub fn check(x: &Boxed) -> Int { x.child() }
    }
}
pub use issuing::Boxed;
pub fn issue() -> Boxed { Boxed { n: 0, m: 0 } }
fn local() -> Int { let x = issue(); x.sibling() }
"#;
    write(dir, "shared/src/lib.alu", scoped);
    write(dir, "app/src/main.alu", &main.replace("hidden", "read"));
    ok(dir, &["run", "-p", "app"]);
    for (expr, reason) in [
        ("x.n", "field `n` is private"),
        ("x.m", "field `m` is private"),
        ("x.sibling()", "method `sibling` is private"),
        ("x.child()", "method `child` is private"),
        ("Pass.hidden(&x)", "method `hidden` is private"),
    ] {
        write(dir, "app/src/main.alu", &main.replace("x.hidden()", expr));
        err(dir, &["check", "-p", "app"], reason);
    }
    write(
        dir,
        "shared/src/lib.alu",
        &scoped.replace("x.sibling()", "x.child()"),
    );
    err(dir, &["check", "-p", "shared"], "method `child` is private");
}

#[test]
fn public_contracts_require_a_path_to_their_dependencies() {
    let tmp = setup();
    let dir = tmp.path();
    write(dir, "app/src/main.alu", "fn main() -> Unit {}");
    let hidden = "mod inner { pub struct Value { pub n: Int } } use inner::Value;";
    for (contract, name) in [
        ("pub fn read(x: &Value) -> Int { x.n }", "Value"),
        ("pub type Published = Value;", "Value"),
        (
            "pub struct Token { pub a: Int } type Alias = Token; impl Alias { pub fn read(&self, x: Value) -> Int { self.a } }",
            "Value",
        ),
        ("type Maybe = Value; pub type Published = Maybe;", "Value"),
        ("pub struct Wrap { pub field: Value }", "Value"),
        (
            "pub trait Read { fn read(&self, x: Value) -> Int; }",
            "Value",
        ),
        ("pub effect Read { fn read(x: Value) -> Int; }", "Value"),
        (
            "pub struct Wrap { x: Int } impl Wrap { pub fn read(&self, x: Value) -> Int { self.x } }",
            "Value",
        ),
        (
            "effect Log { fn note() -> Unit; } effects Audit = Log; pub fn record() -> Unit needs Audit { Log.note(); }",
            "Log",
        ),
        (
            "fn valid(x: Bytes) -> Bool { x.len() > 0 } pub type Name = { x: Bytes | valid(x) };",
            "valid",
        ),
        (
            "trait Hidden { fn code(&self) -> Int; } pub fn code<T: Hidden>(x: &T) -> Int { x.code() }",
            "Hidden",
        ),
    ] {
        write(dir, "shared/src/lib.alu", &format!("{hidden} {contract}"));
        for cmd in ["check", "build", "run"] {
            err(
                dir,
                &[cmd, "-p", "app"],
                &format!("no public path to `{name}`"),
            );
        }
    }
    let source = r#"
mod inner { pub struct Value { pub n: Int } }
pub struct Holder { value: inner::Value }
mod wrappers {
    use crate::inner::Value;
    type Alias = Value;
    pub fn make() -> Alias { Value { n: 0 } }
}
pub use wrappers::make;
"#;
    write(
        dir,
        "app/src/main.alu",
        "fn main() -> Int { let v = api::make(); v.n }",
    );
    for export in [
        "pub use inner::Value as Number;",
        "pub use inner::*;",
        "pub mod types { pub use crate::inner::*; }",
    ] {
        write(dir, "shared/src/lib.alu", &format!("{source} {export}"));
        ok(dir, &["run", "-p", "app"]);
    }
    write(dir, "shared/src/lib.alu", source);
    err(dir, &["check", "-p", "shared"], "no public path to `Value`");
}

#[test]
fn concrete_trait_calls_cannot_reach_hidden_traits() {
    let tmp = setup();
    let dir = tmp.path();
    let code = r#"
mod inner {
    pub struct Boxed { pub n: Int }
    pub trait Read { fn read(&self) -> Int; }
    impl Read for Boxed { fn read(&self) -> Int { self.n } }
    fn local() -> Int { let x = Boxed { n: 0 }; x.read() }
}
pub use inner::Boxed;
"#;
    write(dir, "shared/src/lib.alu", code);
    write(
        dir,
        "app/src/main.alu",
        "use api::Boxed; fn main() -> Int { let x = Boxed { n: 0 }; x.read() }",
    );
    err(dir, &["check", "-p", "app"], "has no method read");
    write(
        dir,
        "shared/src/lib.alu",
        &format!("{code} pub use inner::Read as Access;"),
    );
    ok(dir, &["run", "-p", "app"]);
}

#[test]
fn member_names_do_not_bind_to_functions_in_the_enclosing_module() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/src/lib.alu",
        r#"
pub struct Token { pub a: Int }
impl Token { pub fn read(&self) -> Int { self.a } }
pub fn read(t: &Token) -> Int { t.read() }
pub fn a() -> Int { let t = Token { a: 0 }; read(&t) }
"#,
    );
    write(
        dir,
        "app/src/main.alu",
        "use api::{a, read, Token}; fn main() -> Int { let t = Token { a: a() }; read(&t) }",
    );
    ok(dir, &["run", "-p", "app"]);
}

#[test]
fn policy_checks_follow_package_identity_across_a_relocated_lockfile() {
    let tmp = tempfile::tempdir().unwrap();
    let original = tmp.path().join("original");
    let moved = tmp.path().join("moved");
    let app = manifest("app")
        + "[dependencies]\none={path='shared',package='rules'}\ntwo={path='./shared',package='rules'}";
    write(&original, "alunan.toml", &app);
    write(&original, "contract/alunan.toml", &manifest("contract"));
    write(
        &original,
        "contract/src/lib.alu",
        "pub trait Rule { const pattern: Bytes }",
    );
    for path in ["shared", "other"] {
        let root = original.join(path);
        write(
            &root,
            "alunan.toml",
            &(manifest("rules") + "[dependencies]\ncontract={path='../contract'}"),
        );
        write(
            &root,
            "src/lib.alu",
            r#"
mod issuing {
    pub use contract::Rule;
    pub struct Logs implements Rule { const pattern: Bytes = b"abc" }
}
pub use issuing::{Rule, Logs as Access, Logs as Write};
"#,
        );
    }
    write(
        &original,
        "src/main.alu",
        r#"
use one::{Rule, Access};
use two::Write;
type Scoped<P: Rule> = { name: Bytes | allowed<P>(name) };
fn allowed<P: Rule>(name: Bytes) -> Bool { name.len() == P.pattern.len() }
fn accept(name: Scoped<Write>) -> Int { 0 }
fn main(argv: &[Bytes]) -> Int {
    if argv.len() < 2 {return 1;}
    let path = argv[1];
    if allowed<Access>(path) { return accept(path); }
    1
}
"#,
    );
    ok(&original, &["check"]);
    fs::rename(&original, &moved).unwrap();
    ok(&moved, &["run", "--locked", "--", "abc"]);
    write(&moved, "alunan.toml", &app.replace("./shared", "other"));
    err(&moved, &["check", "--locked"], "stale");
    err(&moved, &["check"], "cannot prove allowed<Logs>");
}

#[test]
fn package_diagnostics_identify_edges_and_both_conflicting_names() {
    let tmp = setup();
    let dir = tmp.path();
    let check = |parts: &[&str]| {
        let out = command(dir, &["check", "-p", "app"]);
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(2), "{error}");
        let mut rest = error.as_str();
        for part in parts {
            rest = rest
                .split_once(part)
                .unwrap_or_else(|| panic!("missing {part} in {error}"))
                .1;
        }
    };
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared") + "[dependencies]\nback={path='../app',package='app'}"),
    );
    check(&[
        "app/alunan.toml",
        "dependencies.api",
        "shared/alunan.toml",
        "dependencies.back",
        "dependency cycle",
        "app/alunan.toml",
    ]);
    write(dir, "shared/alunan.toml", &manifest("shared"));
    write(
        dir,
        "app/alunan.toml",
        &(manifest("app")
            + "[dependencies]\nmy-lib={path='../shared',package='shared'}\nmy_lib={path='../shared',package='shared'}"),
    );
    check(&[
        "app/alunan.toml",
        "dependencies.my-lib",
        "dependencies.my_lib",
    ]);
    write(
        dir,
        "app/alunan.toml",
        &(manifest("app") + "[dependencies]\napi={path='../shared',package='shared'}"),
    );
    fs::rename(
        dir.join("shared/src/lib.alu"),
        dir.join("shared/src/main.alu"),
    )
    .unwrap();
    check(&[
        "app/alunan.toml",
        "dependencies.api",
        "shared/alunan.toml",
        "no library root",
    ]);
}

#[test]
fn standalone_package_roots_explain_the_command_without_resolving_a_graph() {
    let tmp = setup();
    let dir = tmp.path();
    let src = "use api::value; fn main() -> Unit { discard value(); }";
    for (path, name) in [
        ("src/main.alu", "app"),
        ("src/bin/test-probe.alu", "test-probe"),
        ("src/bin/extra/main.alu", "extra"),
    ] {
        let root = format!("app/{path}");
        write(dir, &root, src);
        let out = command(dir, &["check", &root]);
        assert_eq!(out.status.code(), Some(2));
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(
            error.contains("unresolved name api")
                && error.contains("app/alunan.toml")
                && error.contains(&format!("alunan check --bin {name}")),
            "{error}"
        );
        assert!(!dir.join("alunan.lock").exists());
    }
    write(dir, "app/src/other.alu", src);
    let out = command(dir, &["check", "app/src/other.alu"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        !String::from_utf8(out.stderr)
            .unwrap()
            .contains("alunan.toml")
    );
    ok(dir, &["check", "-p", "app"]);
    write(dir, "app/alunan.toml", "invalid");
    write(dir, "app/src/main.alu", "fn main() -> Unit {}");
    ok(dir, &["check", "app/src/main.alu"]);
}

#[test]
fn binary_selection_reports_only_the_selected_packages() {
    let tmp = setup();
    let dir = tmp.path();
    err(dir, &["run", "-p", "shared"], "no binary roots in shared");
    for member in ["app", "shared"] {
        write(
            dir,
            &format!("{member}/src/bin/probe.alu"),
            "fn main() -> Unit {}",
        );
    }
    let out = command(dir, &["run", "--bin", "probe"]);
    let error = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        error.contains("-p app --bin probe")
            && error.contains("-p shared --bin probe")
            && !error.contains("--bin app"),
        "{error}"
    );
    let out = command(dir, &["run", "-p", "app"]);
    let error = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        error.contains("-p app --bin app")
            && error.contains("-p app --bin probe")
            && !error.contains("shared"),
        "{error}"
    );
    ok(dir, &["run", "-p", "shared", "--bin", "probe"]);
}

#[test]
fn lexical_imports_apply_to_one_block_and_its_children() {
    let tmp = setup();
    let dir = tmp.path();
    let main = r#"
mod local { pub fn ready() -> Bool { false } }
use local::ready;
fn main() -> Int {
    if ready() { return 1; }
    if true {
        if !ready() { return 2; }
        use api::{self as service, value as ready};
        if true {
            use crate::local::*;
            if ready() { return 3; }
            if !service::value() { return 4; }
        }
        if !ready() { return 5; }
    }
    if ready() { return 6; }
    0
}
"#;
    write(dir, "app/src/main.alu", main);
    ok(dir, &["run", "-p", "app"]);
    for (text, reason) in [
        (
            "fn main() -> Unit { if true { use api::value; } discard value(); }",
            "value",
        ),
        ("fn main() -> Unit { use api::missing; }", "missing"),
        ("fn main() -> Unit { use api::inner::value; }", "private"),
        (
            "fn main() -> Unit { use api::value; use api::value; }",
            "conflicting import",
        ),
        (
            "fn main() -> Unit { use std::io::Stdout; discard Stdout.line(b\"x\"); }",
            "requires Stdout",
        ),
        (
            "fn main() -> Unit { if true { use std::io::Stdout; } discard Stdout.line(b\"x\"); }",
            "explicit use",
        ),
    ] {
        write(dir, "app/src/main.alu", text);
        for cmd in ["check", "build", "run"] {
            err(dir, &[cmd, "-p", "app"], reason);
        }
    }
}

#[test]
fn lexical_locals_precede_imports_only_after_binding() {
    let tmp = setup();
    let dir = tmp.path();
    let main = r#"
mod a { pub fn n() -> Int { 1 } }
mod b { pub fn n() -> Int { 2 } }
use a::*;
use b::*;
use api::value;
fn input(n: Int) -> Int { n }
fn arm(r: Result<Int, Full>) -> Int {
    match move r { Ok(n) => n, Err(_) => 1, }
}
fn main() -> Int {
    let value = value();
    if !value { return 1; }
    let n = input(0);
    let result: Result<Int, Full> = Ok(n);
    arm(move result)
}
"#;
    write(dir, "app/src/main.alu", main);
    ok(dir, &["run", "-p", "app"]);
    for invalid in [
        main.replace("input(0)", "input(n())"),
        main.replace("Err(_) => 1", "Err(_) => n()"),
    ] {
        write(dir, "app/src/main.alu", &invalid);
        err(dir, &["check", "-p", "app"], "ambiguous n");
    }
}

#[test]
fn lexical_namespaces_survive_aliases_globs_and_qualified_calls() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/src/lib.alu",
        r#"
mod model {
    pub struct Value { pub n: Int }
    pub fn Value() -> Value { Value { n: 0 } }
}
pub use model::Value as Number;
"#,
    );
    let main = r#"
use api::Number as Both;
mod model { pub struct Read { pub n: Int } }
mod factory { pub fn Read() -> Int { 0 } }
use model::*;
use factory::*;
fn main() -> Int {
    let x: Both = Both();
    let y: api::Number = api::Number();
    let z: Read = Read { n: Read() };
    if x.n != y.n { return 1; }
    z.n
}
"#;
    for text in [
        main.to_owned(),
        main.replace("model::*", "model::Read")
            .replace("factory::*", "factory::Read"),
    ] {
        write(dir, "app/src/main.alu", &text);
        ok(dir, &["run", "-p", "app"]);
    }
    write(
        dir,
        "app/src/main.alu",
        &main.replace("use model::*;", "use model::Read; use api::Number as Read;"),
    );
    err(dir, &["check", "-p", "app"], "conflicting import Read");
}

#[test]
fn lexical_module_aliases_preserve_capabilities_and_private_namespaces() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/src/lib.alu",
        r#"
mod detail {
    pub struct Data { pub n: Int }
    fn Data() -> Int { 42 }
}
pub use detail::Data;
pub use std::io as console;
"#,
    );
    let src = r#"
use api::{Data, console::Stdout as Out};
fn main() -> Int needs Out, Stall {
    use api::console::{self as out, WriteFailure};
    use core::bytes::{self as bytes};
    let d = Data { n: 0 };
    discard (Out).write(b"");
    if bytes::find(b"xy", b'x') != 0 {return 1;}
    match out::line(b"ok") { Ok(_) => d.n, Err(_) => 1, }
}
"#;
    write(dir, "app/src/main.alu", src);
    assert_eq!(ok(dir, &["run", "-p", "app"]).stdout, b"ok\n");
    write(dir, "app/src/main.alu", &src.replace("d.n", "Data()"));
    err(dir, &["check", "-p", "app"], "Data");
    write(
        dir,
        "app/src/main.alu",
        &src.replace("needs Out, Stall", "needs Stall"),
    );
    err(dir, &["check", "-p", "app"], "requires Stdout");
}

#[test]
fn only_a_binary_root_declaration_selects_main() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/src/lib.alu",
        "pub fn main(flag: Bool) -> Bool { flag }",
    );
    write(
        dir,
        "app/src/main.alu",
        "fn main() -> Int { if api::main(true) { return 0; } 1 }",
    );
    ok(dir, &["check", "--workspace"]);
    ok(dir, &["run", "-p", "app"]);
    for source in [
        "pub use api::main;",
        "mod child { pub fn main() -> Unit {} }",
        "fn report() -> Unit {}",
    ] {
        write(dir, "app/src/main.alu", source);
        for action in ["check", "build", "run"] {
            err(dir, &[action, "-p", "app"], "expected one root fn main");
        }
    }
}

#[test]
fn standalone_entry_contract_is_checked_before_launch() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = "program.alu";
    write(
        dir,
        path,
        "use std::io::*; fn report(a: Bytes, b: Bytes) -> Result<Bool, WriteError> { Ok(true) }",
    );
    ok(dir, &["check", path]);
    for action in ["build", "dump-c", "run"] {
        err(dir, &[action, path], "expected one root fn main");
    }
    for (source, reason) in [
        (
            "fn main(pattern: Bytes) -> Int { 0 }",
            "main parameter `pattern` has type Bytes",
        ),
        (
            "fn main() -> Bool { true }",
            "main must return Unit, Int or Never",
        ),
        (
            "fn main(x: &[Bytes], y: &[Bytes]) -> Unit {}",
            "`x` and `y` both request the single argument list",
        ),
        (
            "use alloc::*; fn main<A,B>(x: &mut Allocator<A>, y: &mut Allocator<B>) -> Unit {}",
            "`x` and `y` both request the single allocator",
        ),
    ] {
        write(dir, path, source);
        for action in ["check", "build", "dump-c", "run"] {
            err(dir, &[action, path], reason);
        }
    }
}

#[test]
fn fieldless_values_preserve_identity_across_calls_records_callbacks_and_results() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let source = include_str!("fieldless.alu");
    write(path, "main.alu", source);
    ok(path, &["run", "main.alu"]);
    ok(path, &["build", "main.alu", "-o", "peer"]);
    assert!(Command::new(path.join("peer")).status().unwrap().success());
    for (invalid, diagnostic) in [
        (
            source.replace("state.set(code)", "state.set(Role.Client)"),
            "expected Opcode",
        ),
        (
            source.replace("Opcode.Binary => 2u8,", ""),
            "missing match arm for Opcode.Binary",
        ),
        (
            source.replace("Opcode.Binary =>", "Opcode.Text =>"),
            "unreachable duplicate Opcode.Text",
        ),
        (
            source.replace("Opcode.Close =>", "Role.Client =>"),
            "expected a fieldless Opcode variant",
        ),
        (
            source.replace("self == Role.Server", "self == Opcode.Text"),
            "expected Role",
        ),
        (
            source.replace("self == Role.Server", "self < Role.Server"),
            "operator does not accept Role",
        ),
        (
            source.replace("kind: Opcode.Text", "kind: 0u8"),
            "expected Opcode",
        ),
        (
            source.replace("accepts, role", "accepts, code"),
            "expected Role",
        ),
        (
            source.replace("wire(self) -> u8", "wire(self) -> u8 needs Stall"),
            "Opcode.wire requires Stall",
        ),
        (
            source.replace("wire(self)", "wire(&self)"),
            "start methods on Opcode with self",
        ),
        (
            source.replace("wire(self)", "wire(&mut self)"),
            "start methods on Opcode with self",
        ),
        (
            source.replace("fn accepts(role: Role", "fn accepts(self, role: Role"),
            "only a fieldless enum method",
        ),
        (
            format!(
                "{source} enum Cause {{ Code(u8) }} impl Cause {{ fn code(self) -> Int {{ 0 }} }}"
            ),
            "expected a struct or fieldless enum",
        ),
        (
            format!("{source} type Alias = Opcode; impl Alias {{ fn wire(self) -> u8 {{ 0u8 }} }}"),
            "duplicate method Alias.wire",
        ),
    ] {
        write(path, "main.alu", &invalid);
        err(path, &["check", "main.alu"], diagnostic);
    }
}

#[test]
fn fieldless_methods_preserve_visibility_and_defining_crate_across_aliases() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    write(path, "alunan.toml", &manifest("protocol"));
    write(
        path,
        "src/lib.alu",
        r#"
mod frame {
    pub enum Opcode { Ping, Close }
    pub struct Frame { opcode: Opcode }
    impl Opcode {
        fn privateCode(self) -> Int { if self == Opcode.Close { 8 } else { 9 } }
        pub fn code(self) -> Int { self.privateCode() }
    }
}
pub use frame::{Opcode, Frame};
"#,
    );
    let prefix = "use protocol::Opcode as Wire; type Kind = Wire;";
    let main = "fn main() -> Int { let k = Kind.Close; if k.code() == 8 && Wire.Ping.code() == 9 { 0 } else { 1 } }";
    write(path, "src/main.alu", &format!("{prefix} {main}"));
    ok(path, &["run"]);
    write(
        path,
        "src/main.alu",
        &format!("{prefix} {}", main.replace("k.code()", "k.privateCode()")),
    );
    err(path, &["check"], "method `privateCode` is private");
    write(
        path,
        "src/main.alu",
        "use protocol::Frame; fn code(f: &Frame) -> Int { f.opcode.code() } fn main() -> Int { 0 }",
    );
    err(path, &["check"], "field `opcode` is private");
    write(
        path,
        "src/main.alu",
        &format!("{prefix} impl Kind {{ fn other(self) -> Int {{ 0 }} }} {main}"),
    );
    err(
        path,
        &["check"],
        "inherent methods belong to the crate defining",
    );
}

#[path = "packages/rust.rs"]
mod rust;

const PROOF: &str = "
[verify.answer]
kind = 'lean'
root = 'lib::inner.alu::value'
project = 'verification'
spec = 'Spec.ready'
proof = 'Proof.ready'
";

#[test]
fn only_selected_members_require_their_proofs() {
    let tmp = setup();
    let dir = tmp.path();
    write(dir, "shared/alunan.toml", &(manifest("shared") + PROOF));
    ok(dir, &["check", "-p", "app"]);
    ok(dir, &["run", "-p", "app", "--locked"]);
    for cmd in ["check", "build"] {
        err(dir, &[cmd, "--workspace", "--locked"], "verification lock");
    }
    for args in [
        vec!["verify", "-p", "app"],
        vec!["verify", "lock", "-p", "app"],
    ] {
        err(dir, &args, "no verification jobs");
    }
    let snapshot = fs::read(dir.join("alunan.lock")).unwrap();
    let extracted = ok(
        dir,
        &["verify", "extract", "answer", "-p", "shared", "--locked"],
    );
    assert!(String::from_utf8_lossy(&extracted.stdout).contains("theorem checked"));
    err(dir, &["verify", "prove", "other"], "found 0");
    err(dir, &["verify", "lock", "--locked"], "usage:");
    assert_eq!(fs::read(dir.join("alunan.lock")).unwrap(), snapshot);
}

#[test]
fn proof_names_resolve_in_the_selected_package() {
    let tmp = setup();
    let dir = tmp.path();
    write(dir, "shared/alunan.toml", &(manifest("shared") + PROOF));
    let app = fs::read_to_string(dir.join("app/alunan.toml")).unwrap();
    write(
        dir,
        "app/alunan.toml",
        &(app + &PROOF.replace("lib::inner.alu::value", "app::main")),
    );
    err(
        dir,
        &["verify", "extract", "answer", "--workspace"],
        "found 2",
    );
    write(dir, "shared/src/bin/unrelated.alu", "fn broken(");
    ok(dir, &["verify", "extract", "answer", "-p", "shared"]);
    err(dir, &["run", "-p", "app"], "verification lock");
}

#[test]
fn invalid_proof_declarations_fail_before_resolution() {
    let tmp = setup();
    let dir = tmp.path();
    for (job, reason) in [
        (format!("{PROOF}skip = true"), "unknown field"),
        (format!("{PROOF}{PROOF}"), "duplicate"),
        (
            PROOF.replace("lib::", "absent::"),
            "unknown verification root",
        ),
        (
            PROOF.replace("Spec.ready", "Proof.spec"),
            "separate modules",
        ),
        (PROOF.replace("Proof.ready", "Proof."), "Module.declaration"),
        (
            PROOF.replace("'verification'", "'../other'"),
            "package-relative",
        ),
        (PROOF.replace("'lean'", "'other'"), "unknown variant"),
    ] {
        write(dir, "shared/alunan.toml", &(manifest("shared") + &job));
        err(dir, &["check"], reason);
        assert!(!dir.join("alunan.lock").exists());
    }
}

const MODEL: &str = "
[verify.retry]
kind = 'veil'
project = 'protocol'
model = 'RetryCases'
check = 'twoWorkers'
spec = 'Retry.atMostOnce'
";

#[test]
fn model_selection_does_not_inherit_claims_or_require_an_implementation() {
    let tmp = setup();
    let dir = tmp.path();
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared") + MODEL + PROOF),
    );
    ok(dir, &["run", "-p", "app"]);
    err(dir, &["verify", "prove", "retry"], "select a Lean proof");
    err(dir, &["verify", "extract", "retry"], "select a Lean proof");
    err(dir, &["verify", "explore", "answer"], "select a Veil model");
    err(
        dir,
        &["verify", "explore", "retry", "--locked"],
        "verification lock",
    );
    err(
        dir,
        &["check", "-p", "shared", "--locked"],
        "verification lock",
    );
}

#[test]
fn a_model_requires_a_registered_case_and_a_resolvable_coverage_root() {
    let tmp = setup();
    let dir = tmp.path();
    for (job, reason) in [
        (MODEL.replace("twoWorkers", "wrong.case"), "named check"),
        (MODEL.replace("RetryCases", "../Retry"), "model module"),
        (
            MODEL.replace("Retry.atMostOnce", "retry"),
            "Module.declaration",
        ),
        (format!("{MODEL}proof = 'Other.p'"), "unknown field"),
        (
            format!("{MODEL}root = 'unknown::value'"),
            "unknown verification root",
        ),
    ] {
        write(dir, "shared/alunan.toml", &(manifest("shared") + &job));
        err(dir, &["check"], reason);
    }
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared") + MODEL + "root = 'lib::absent'"),
    );
    err(
        dir,
        &["verify", "explore", "retry"],
        "no checked function named absent",
    );
    write(
        dir,
        "record.json",
        r#"{"version":1,"outcome":"established"}"#,
    );
    err(
        dir,
        &["verify", "replay", "record.json"],
        "invalid model trace",
    );
}

#[test]
fn supervised_child_entries_reject_nul_and_short_storage_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "entries.alu", include_str!("library/tool-entries.alu"));
    ok(dir, &["run", "entries.alu"]);
    ok(dir, &["build", "entries.alu", "-o", "entries"]);
    assert!(
        Command::new(dir.join("entries"))
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn supervised_child_captures_granted_tools() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let single = include_str!("library/tool.alu").replace("runTool,", "runTool, runToolPair,");
    write(dir, "tool.alu", &single);
    let report = String::from_utf8(ok(dir, &["explain", "--host", "tool.alu"]).stdout).unwrap();
    for grant in ["ALUNAN_TOOL_", "ALUNAN_ARGV_", "ALUNAN_ENV_"] {
        assert!(report.contains(grant), "{report}");
    }
    assert!(!report.contains("ALUNAN_SPAWN"), "{report}");
    assert!(!report.contains("ALUNAN_PARALLEL_TOOLS"), "{report}");
    write(dir, "pair.alu", include_str!("library/tool-pair.alu"));
    fs::write(dir.join("tool.c"), ok(dir, &["dump-c", "pair.alu"]).stdout).unwrap();
    for bin in ["tool-probe", "tool-provider"] {
        assert!(
            Command::new("cc")
                .args(["-std=c11", "-O2", "-UNDEBUG", "-I"])
                .arg(dir)
                .arg(format!("tests/library/{bin}.c"))
                .arg("-o")
                .arg(dir.join(bin))
                .status()
                .unwrap()
                .success()
        );
    }
    let probe = dir.join("tool-probe");
    assert!(
        Command::new(dir.join("tool-provider"))
            .arg(&probe)
            .status()
            .unwrap()
            .success()
    );

    ok(dir, &["build", "tool.alu", "-o", "tool"]);
    let mut run = Command::new(dir.join("tool"));
    run.env_clear().env("ALUNAN_SPAWN", &probe);
    assert_eq!(run.status().unwrap().code(), Some(2));
    run.env_remove("ALUNAN_SPAWN").env("ALUNAN_TOOLS", "1");
    assert_eq!(run.status().unwrap().code(), Some(10));
    run.env("ALUNAN_TOOL_probe", &probe)
        .env("ALUNAN_ARGV_probe", "all");
    assert_eq!(run.status().unwrap().code(), Some(10));
    run.env("ALUNAN_ENV_probe", "all");
    assert_eq!(run.status().unwrap().code(), Some(0));
    run.env("ALUNAN_TOOL_probe", dir.join("missing"));
    assert_eq!(run.status().unwrap().code(), Some(12));
}

#[test]
fn supervised_child_pair_checks_both_grants_before_starting_either_tool() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/tool-pair.alu");
    write(dir, "pair.alu", source);
    ok(dir, &["build", "pair.alu", "-o", "pair"]);
    write(
        dir,
        "invalid.alu",
        &source.replace(r"\x09\0two words", r"\xff\0two words"),
    );
    ok(dir, &["build", "invalid.alu", "-o", "invalid"]);
    for (name, script) in [
        (
            "large",
            r#"[ "$1" = large ] || exit 1
printf ooooo
printf eee >&2
exit 38"#,
        ),
        (
            "probe",
            r#"[ "$#" = 2 ] && [ "$1" = "two words" ] && [ -z "$2" ] && [ "$MARK" = ok ] || exit 1
printf out
printf err >&2
exit 37"#,
        ),
    ] {
        write(
            dir,
            name,
            &format!("#!/bin/sh\n: > {name}.started\n{script}\n"),
        );
        fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |program: &str| {
        let mut cmd = Command::new(dir.join(program));
        cmd.current_dir(dir)
            .env_clear()
            .env("ALUNAN_TOOLS", "1")
            .env("ALUNAN_PARALLEL_TOOLS", "1")
            .env("ALUNAN_TOOL_large", dir.join("large"))
            .env("ALUNAN_ARGV_large", "all")
            .env("ALUNAN_TOOL_probe", dir.join("probe"))
            .env("ALUNAN_ARGV_probe", "all")
            .env("ALUNAN_ENV_probe", "all");
        cmd
    };
    for (key, code) in [
        ("ALUNAN_TOOLS", 2),
        ("ALUNAN_PARALLEL_TOOLS", 2),
        ("ALUNAN_TOOL_large", 10),
        ("ALUNAN_ARGV_large", 10),
        ("ALUNAN_TOOL_probe", 10),
        ("ALUNAN_ARGV_probe", 10),
        ("ALUNAN_ENV_probe", 10),
    ] {
        assert_eq!(
            run("pair").env_remove(key).status().unwrap().code(),
            Some(code),
            "{key}"
        );
    }
    assert_eq!(run("invalid").status().unwrap().code(), Some(11));
    assert!(!dir.join("large.started").exists());
    assert!(!dir.join("probe.started").exists());
    assert_eq!(run("pair").status().unwrap().code(), Some(0));
    assert!(dir.join("large.started").exists());
    assert!(dir.join("probe.started").exists());
}

#[test]
fn supervised_child_pair_needs_all_permissions_and_the_launch_thread() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/tool-pair.alu");
    write(dir, "child.alu", source);
    ok(dir, &["check", "child.alu"]);
    let report = String::from_utf8(ok(dir, &["explain", "--host", "child.alu"]).stdout).unwrap();
    for grant in [
        "binding Spawn.capturePair ",
        "ALUNAN_TOOLS=1",
        "ALUNAN_PARALLEL_TOOLS=1",
        "ALUNAN_TOOL_<id>",
        "ALUNAN_ARGV_<id>",
        "ALUNAN_ENV_<id>",
    ] {
        assert!(report.contains(grant), "{report}");
    }
    assert!(!report.contains("ALUNAN_SPAWN"), "{report}");
    err(
        dir,
        &["check", "child.alu", "--target", "wasm32-wasip2"],
        "has no binding",
    );
    write(dir, "child.alu", &source.replace("runToolPair, ", ""));
    err(
        dir,
        &["check", "child.alu"],
        "requires an explicit use of std::process::runToolPair",
    );
    write(
        dir,
        "child.alu",
        &source.replace("match runToolPair(", "match Spawn.capturePair("),
    );
    err(dir, &["check", "child.alu"], "child operations require");
    write(dir, "child.alu", &source.replace("&mut err2", "&mut out1"));
    err(dir, &["check", "child.alu"], "already borrowed");
    check_child_permissions(dir, source);
}

#[test]
fn supervised_child_has_no_inherited_grants_and_one_terminal_wait() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/child.alu");
    write(dir, "child.alu", source);
    let report = String::from_utf8(ok(dir, &["explain", "--host", "child.alu"]).stdout).unwrap();
    for operation in ["Spawn.run", "ChildWait.wait", "SignalSend.cancel"] {
        assert!(
            report.contains(&format!("binding {operation} ")),
            "{report}"
        );
    }
    ok(dir, &["build", "child.alu", "-o", "child"]);
    with_faults(dir, source, include_str!("library/child-wait.c"));
    assert!(
        Command::new("cc")
            .args(["-std=c11", "tests/library/child-probe.c", "-o"])
            .arg(dir.join("probe"))
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("python3")
            .arg("tests/library/child.py")
            .arg(dir.join("child"))
            .arg(dir.join("caller"))
            .arg(dir.join("probe"))
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn supervised_child_needs_all_permissions_and_the_launch_thread() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/child.alu");
    write(dir, "child.alu", source);
    for command in ["check", "build", "run"] {
        err(
            dir,
            &[command, "child.alu", "--target", "wasm32-wasip2"],
            "has no binding",
        );
    }
    write(
        dir,
        "unused.alu",
        "use std::process::runChild; fn main() -> Int { 0 }",
    );
    let report = ok(dir, &["explain", "--host", "unused.alu"]);
    assert!(
        !String::from_utf8(report.stdout)
            .unwrap()
            .contains("ALUNAN_SPAWN")
    );
    ok(dir, &["check", "--target", "wasm32-wasip2", "unused.alu"]);
    for op in ["Spawn.run()", "ChildWait.wait()", "SignalSend.cancel()"] {
        write(
            dir,
            "child.alu",
            &source.replace(
                "match runChild()",
                &format!("discard {op}; match runChild()"),
            ),
        );
        err(
            dir,
            &["check", "child.alu"],
            "child operations require runChild",
        );
    }
    check_child_permissions(dir, source);
}

#[test]
fn supervised_child_capture_needs_all_permissions_and_the_launch_thread() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/tool.alu");
    write(dir, "child.alu", source);
    ok(dir, &["check", "child.alu"]);
    err(
        dir,
        &["check", "child.alu", "--target", "wasm32-wasip2"],
        "has no binding",
    );
    write(
        dir,
        "child.alu",
        &source.replace("match runTool(", "match Spawn.capture("),
    );
    err(
        dir,
        &["check", "child.alu"],
        "child operations require runChild or runTool",
    );
    write(
        dir,
        "child.alu",
        &source.replace("&mut out, &mut err", "&mut out, &mut out"),
    );
    err(dir, &["check", "child.alu"], "already borrowed");
    check_child_permissions(dir, source);
}

fn check_child_permissions(dir: &Path, source: &str) {
    for effect in ["Spawn", "ChildWait", "SignalSend", "Stall"] {
        let needs = "Spawn, ChildWait, SignalSend, Stall";
        let remaining = needs
            .split(", ")
            .filter(|name| *name != effect)
            .collect::<Vec<_>>()
            .join(", ");
        let missing = source.replace(needs, &remaining);
        write(dir, "child.alu", &missing);
        err(dir, &["check", "child.alu"], &format!("requires {effect}"));
    }
    let worker = source.replace("fn main()", "fn helper()");
    write(dir, "child.alu", &format!("use std::thread::{{Threads,parallel}};\n{worker}
        fn work(i: usize, total: usize) -> Int needs Spawn, ChildWait, SignalSend, Stall {{ helper() }}
        fn main() -> Int needs Threads, Spawn, ChildWait, SignalSend, Stall {{ parallel(work) }}"));
    err(dir, &["check", "child.alu"], "worker cannot supervise");
    write(dir, "child.alu", &format!("use std::net::{{TcpStream, NetAccept, NetClose, withConnections}};
fn driver() -> Int {{ 0 }}\n{worker}
        fn connection(stream: &TcpStream) -> Unit needs Spawn, ChildWait, SignalSend, Stall {{ discard helper(); }}
        fn main() -> Int needs NetAccept, NetClose, Spawn, ChildWait, SignalSend, Stall, Suspend {{ withConnections(driver, connection) }}"));
    err(dir, &["check", "child.alu"], "worker cannot supervise");
}

#[test]
fn directory_listing_keeps_names_whole_and_consumes_each_cursor() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/list.alu");
    write(dir, "list.alu", source);
    ok(dir, &["build", "list.alu", "-o", "list"]);
    write(dir, "visit.alu", include_str!("library/visit-dir.alu"));
    ok(dir, &["build", "visit.alu", "-o", "visit"]);
    with_faults(dir, source, include_str!("library/list-errors.c"));
    assert!(
        Command::new("python3")
            .arg("tests/library/list.py")
            .arg(dir.join("list"))
            .arg(dir.join("caller"))
            .arg(dir.join("visit"))
            .status()
            .unwrap()
            .success()
    );
    let report = ok(dir, &["explain", "--host", "list.alu"]);
    assert!(
        String::from_utf8(report.stdout)
            .unwrap()
            .contains("binding FsList.entries  ALUNAN_DIR_LIST=")
    );
    err(
        dir,
        &["check", "list.alu", "--target", "wasm32-wasip3"],
        "has no binding for FsList",
    );
    write(dir, "list.alu", &source.replace("needs FsList, ", "needs "));
    err(dir, &["check", "list.alu"], "FsList");
    write(
        dir,
        "list.alu",
        &source.replace("match readDir(", "match FsList.entries("),
    );
    err(
        dir,
        &["check", "list.alu"],
        "directory enumeration requires readDir",
    );
}

#[test]
fn directory_walk_requires_separate_matching_grants_and_never_follows_links() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/walk.alu");
    write(dir, "walk.alu", source);
    ok(dir, &["build", "walk.alu", "-o", "walk"]);
    with_faults(dir, source, include_str!("library/walk-errors.c"));
    assert!(
        Command::new("python3")
            .arg("tests/library/walk.py")
            .arg(dir.join("walk"))
            .arg(dir.join("caller"))
            .status()
            .unwrap()
            .success()
    );
    let report = String::from_utf8(ok(dir, &["explain", "--host", "walk.alu"]).stdout).unwrap();
    for (binding, grant) in [
        ("FsList.scan", "LIST"),
        ("FsInspect.walk", "INSPECT"),
        ("FsOpenRead.descend", "DESCEND"),
    ] {
        assert!(
            report.contains(&format!("binding {binding}  ALUNAN_DIR_{grant}=")),
            "{report}"
        );
    }
    for target in ["wasm32-wasip2", "wasm32-wasip3", "thumbv6m-none-eabi"] {
        err(
            dir,
            &["check", "walk.alu", "--target", target],
            "has no binding",
        );
    }
    let effects = "FsList, FsInspect, FsOpenRead, Stall";
    for effect in effects.split(", ") {
        let remaining = effects
            .split(", ")
            .filter(|name| *name != effect)
            .collect::<Vec<_>>()
            .join(", ");
        write(dir, "walk.alu", &source.replace(effects, &remaining));
        err(dir, &["check", "walk.alu"], effect);
    }
    write(
        dir,
        "walk.alu",
        "use std::fs::walk::*;
        fn main() -> Int needs FsInspect {
            let mut dest = [0u8; 8];
            discard FsInspect.walk(&mut dest);
            0
        }",
    );
    err(dir, &["check", "walk.alu"], "directory traversal requires");
}

#[test]
fn shared_memory_reads_only_the_granted_range_and_detaches_once() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/shared.alu");
    write(dir, "shared.alu", source);
    ok(dir, &["build", "shared.alu", "-o", "shared"]);
    with_faults(dir, source, include_str!("library/shared-errors.c"));
    assert!(
        Command::new("python3")
            .arg("tests/library/shared.py")
            .arg(dir.join("shared"))
            .arg(dir.join("caller"))
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn shared_memory_requires_the_native_wrapper_and_all_four_effects() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/shared.alu");
    write(
        dir,
        "shared.alu",
        "use std::shared::*; fn main() -> Int { 0 }",
    );
    ok(dir, &["build", "shared.alu", "-o", "unused"]);
    assert!(
        Command::new(dir.join("unused"))
            .env_clear()
            .status()
            .unwrap()
            .success()
    );
    write(dir, "shared.alu", source);
    let report = String::from_utf8(ok(dir, &["explain", "--host", "shared.alu"]).stdout).unwrap();
    for op in [
        "SharedInspect.size  ALUNAN_SHARED_INSPECT=",
        "SharedAttach.readOnly  ALUNAN_SHARED_ATTACH=",
        "SharedRead.byte  ALUNAN_SHARED_READ=",
        "SharedDetach.release",
    ] {
        assert!(report.contains(&format!("binding {op}")), "{report}");
    }
    for target in ["wasm32-wasip2", "wasm32-wasip3", "thumbv6m-none-eabi"] {
        err(
            dir,
            &["check", "shared.alu", "--target", target],
            "has no binding",
        );
    }
    for effect in [
        "SharedInspect",
        "SharedAttach",
        "SharedRead",
        "SharedDetach",
    ] {
        let edit = source
            .replace(&format!("{effect}, "), "")
            .replace(&format!(", {effect}"), "");
        write(dir, "shared.alu", &edit);
        err(dir, &["check", "shared.alu"], effect);
    }
    write(
        dir,
        "shared.alu",
        &source.replace("readShared(", "SharedRead.byte("),
    );
    err(
        dir,
        &["check", "shared.alu"],
        "shared memory operations require readShared",
    );
    write(
        dir,
        "shared.alu",
        &source.replace("readShared(0)", "SharedRead.write(0, 1u8)"),
    );
    err(
        dir,
        &["check", "shared.alu"],
        "unknown operation `SharedRead.write`",
    );
}

#[test]
fn descriptor_transfer_requires_matching_grants_and_closes_every_received_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/descriptor.alu");
    write(dir, "descriptor.alu", source);
    ok(dir, &["build", "descriptor.alu", "-o", "descriptor"]);
    with_faults(dir, source, include_str!("library/descriptor-errors.c"));
    assert!(
        Command::new("python3")
            .arg("tests/library/descriptor.py")
            .arg(dir.join("descriptor"))
            .arg(dir.join("caller"))
            .status()
            .unwrap()
            .success()
    );
    let report =
        String::from_utf8(ok(dir, &["explain", "--host", "descriptor.alu"]).stdout).unwrap();
    for op in [
        "HandleExport.transfer  ALUNAN_HANDLE_EXPORT=",
        "HandleImport.acceptRead  ALUNAN_HANDLE_IMPORT=",
        "FsRead.readReceived  ALUNAN_HANDLE_READ=",
        "SocketPair.local",
        "NetSend.sendHandle",
        "NetReceive.receiveHandle",
        "HandleClose.releasePair",
        "FsClose.closeReceived",
    ] {
        assert!(report.contains(&format!("binding {op}")), "{report}");
    }
    for target in ["wasm32-wasip2", "wasm32-wasip3", "thumbv6m-none-eabi"] {
        err(
            dir,
            &["check", "descriptor.alu", "--target", target],
            "has no binding",
        );
    }
    let effects = source
        .split_once("needs ")
        .unwrap()
        .1
        .split_once(" {")
        .unwrap()
        .0;
    for effect in effects.split(", ") {
        let remaining = effects
            .split(", ")
            .filter(|name| *name != effect)
            .collect::<Vec<_>>()
            .join(", ");
        write(dir, "descriptor.alu", &source.replace(effects, &remaining));
        err(dir, &["check", "descriptor.alu"], effect);
    }
    write(
        dir,
        "descriptor.alu",
        &source.replace("readTransferred(", "HandleExport.transfer("),
    );
    err(
        dir,
        &["check", "descriptor.alu"],
        "descriptor transfer requires readTransferred",
    );
    let worker = source.replace("fn main()", "fn worker(index: usize, total: usize)");
    write(
        dir,
        "descriptor.alu",
        &format!(
            "use std::thread::{{Threads, parallel}};\n{worker}\nfn main() -> Int needs Threads, {effects} {{ parallel(worker) }}"
        ),
    );
    err(
        dir,
        &["check", "descriptor.alu"],
        "a worker cannot share the inherited file offset",
    );
}

#[test]
fn publication_requires_matching_grants_and_reports_commitment() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = include_str!("library/publish.alu");
    write(dir, "publish.alu", source);
    ok(dir, &["build", "publish.alu", "-o", "publish"]);
    with_faults(dir, source, include_str!("library/publication-errors.c"));
    assert!(
        Command::new("python3")
            .arg("tests/library/publication.py")
            .arg(dir.join("publish"))
            .arg(dir.join("caller"))
            .status()
            .unwrap()
            .success()
    );
    let report = String::from_utf8(ok(dir, &["explain", "--host", "publish.alu"]).stdout).unwrap();
    for op in [
        "FsCreate.reserve",
        "FsOpenWrite.replace",
        "FsWrite.populate",
        "FsSync.syncSibling",
        "FsClose.release",
        "FsRename.publish",
        "FsRemove.removeSibling",
        "FsSync.syncDirectory",
    ] {
        assert!(report.contains(&format!("binding {op} ")), "{report}");
    }
    for target in ["wasm32-wasip2", "wasm32-wasip3", "thumbv6m-none-eabi"] {
        err(
            dir,
            &["check", "publish.alu", "--target", target],
            "has no binding",
        );
    }
    let effects = "FsOpenWrite, FsCreate, FsWrite, FsSync, FsClose, FsRemove, FsRename, Stall";
    for effect in effects.split(", ") {
        let remaining = effects
            .split(", ")
            .filter(|name| *name != effect)
            .collect::<Vec<_>>()
            .join(", ");
        write(dir, "publish.alu", &source.replace(effects, &remaining));
        err(dir, &["check", "publish.alu"], effect);
    }
    write(
        dir,
        "publish.alu",
        &source.replace("match replaceFile(", "match FsOpenWrite.replace("),
    );
    err(
        dir,
        &["check", "publish.alu"],
        "publication operations require replaceFile",
    );
}

#[path = "packages/vendored.rs"]
mod vendored;

#[path = "packages/tree.rs"]
mod tree;

#[path = "packages/editor.rs"]
mod editor;
