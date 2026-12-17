use super::*;

fn checksum(dir: &Path, path: &str, version: u8, extra: &str) {
    write(
        dir,
        &format!("{path}/Cargo.toml"),
        &format!(
            r#"
[package]
name = "my-checksum"
version = "{version}.0.0"
edition = "2021"
[lib]
name = "digest"
[features]
default = ["std"]
std = []
fast = []
{extra}
"#
        ),
    );
    write(
        dir,
        &format!("{path}/src/lib.rs"),
        r#"#![no_std]
pub fn hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |sum, b| sum.wrapping_add(*b as u32))
}
"#,
    );
}

fn application(dir: &Path, dep: &str) {
    write(
        dir,
        "alunan.toml",
        &(manifest("app") + "[rust.dependencies]\nchecksums = " + dep),
    );
    write(dir, "src/main.alu", "fn main() -> Unit {}");
}

fn report(dir: &Path, args: &[&str]) -> String {
    let mut cmd = vec!["explain", "--host"];
    cmd.extend(args);
    String::from_utf8(ok(dir, &cmd).stdout).unwrap()
}

#[test]
fn package_build_keeps_transitive_cargo_inputs_and_custom_library_roots() {
    let work = tempfile::tempdir().unwrap();
    let dir = work.path();
    application(dir, "{package='my-checksum',path='checksum'}");
    checksum(
        dir,
        "checksum",
        1,
        "[dependencies]\nhelper={path='../helper'}",
    );
    write(
        dir,
        "helper/Cargo.toml",
        "[package]\nname='helper'\nversion='1.0.0'\nedition='2021'\n[lib]\npath='entry.data'",
    );
    write(dir, "helper/entry.data", "#![no_std]\n");
    ok(dir, &["check"]);
    fs::hard_link(dir.join("helper/entry.data"), dir.join("alias")).unwrap();
    for path in ["checksum/src/lib.rs", "helper/Cargo.toml", "alias"] {
        let before = fs::read(dir.join(path)).unwrap();
        err(dir, &["build", "--locked", "-o", path], "cannot replace");
        assert_eq!(fs::read(dir.join(path)).unwrap(), before);
    }
    err(
        dir,
        &["build", "--locked", "-o", "helper/build.rs"],
        "cannot replace",
    );
    assert!(!dir.join("helper/build.rs").exists());
}

#[test]
fn locked_resolution_restores_a_moved_checkout_and_pins_feature_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("first");
    checksum(&dir, "checksum", 1, "");
    application(
        &dir,
        "{package='my-checksum', path='checksum', features=['fast']}",
    );
    write(
        &dir,
        ".cargo/config.toml",
        "[build]\nrustc-wrapper='/missing/project-wrapper'\n",
    );
    let out = report(&dir, &[]);
    assert!(
        out.contains(
            "rust.dependencies.checksums -> my-checksum 1.0.0 [fast] library digest ceiling core"
        ),
        "{out}"
    );
    let generated = Path::new(out.split_once(" generated workspace ").unwrap().1.trim());
    assert!(generated.join("alunan_adapter_0/Cargo.toml").is_file());
    let lock = fs::read_to_string(dir.join("alunan.lock")).unwrap();
    assert!(lock.contains(&fs::read_to_string(generated.join("Cargo.lock")).unwrap()));
    assert!(!lock.contains(tmp.path().to_str().unwrap()));
    assert!(!dir.join("checksum/Cargo.lock").exists());
    fs::remove_dir_all(dir.join("target")).unwrap();
    let moved = tmp.path().join("second");
    fs::rename(&dir, &moved).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(&moved)
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_HOME", moved.join(".cargo"))
        .env("RUSTC_WRAPPER", "/missing/wrapper")
        .args(["build", "--locked"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    ok(&moved, &["run", "--locked"]);
    application(&moved, "{package='my-checksum', path='checksum'}");
    err(&moved, &["check", "--locked"], "stale");
    assert_eq!(lock, fs::read_to_string(moved.join("alunan.lock")).unwrap());
    assert!(report(&moved, &[]).contains("my-checksum 1.0.0 []"));
}

#[test]
fn same_alias_resolves_per_package_and_unrelated_roots_stay_independent() {
    let tmp = setup();
    let dir = tmp.path();
    checksum(dir, "first", 1, "");
    checksum(dir, "second", 2, "");
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared")
            + "[rust.dependencies]\nchecksums={package='my-checksum',path='../first'}"),
    );
    write(
        dir,
        "app/alunan.toml",
        &(manifest("app")
            + "[dependencies]\nshared={path='../shared'}\n[rust.dependencies]\nchecksums={package='my-checksum',path='../second',default-features=true,runtime='std'}"),
    );
    write(dir, "app/src/main.alu", "fn main() -> Unit {}");
    write(
        dir,
        "alunan.toml",
        "[workspace]\nmembers=['app','shared','device']",
    );
    write(dir, "device/src/main.alu", "fn main() -> Unit {}");
    write(
        dir,
        "device/alunan.toml",
        &(manifest("device") + "[rust.dependencies]\nchecksums={path='../unavailable'}"),
    );
    let first = report(dir, &["-p", "app"]);
    assert!(first.contains("app/alunan.toml: rust.dependencies.checksums -> my-checksum 2.0.0 [default,std] library digest ceiling std"),"{first}");
    assert!(first.contains("shared/alunan.toml: rust.dependencies.checksums -> my-checksum 1.0.0 [] library digest ceiling core"),"{first}");
    err(dir, &["check", "--workspace"], "unavailable");
    write(
        dir,
        "device/alunan.toml",
        &(manifest("device")
            + "[rust.dependencies]\nchecksums={package='my-checksum',path='../first',default-features=true}"),
    );
    ok(dir, &["check", "--workspace"]);
    assert_eq!(first, report(dir, &["-p", "app", "--locked"]));
    assert!(report(dir, &["-p", "device", "--locked"]).contains("my-checksum 1.0.0 [default,std]"));
}

#[test]
fn concurrent_selections_preserve_both_root_locks() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    checksum(dir, "checksum", 1, "");
    application(dir, "{package='my-checksum',path='checksum'}");
    write(dir, "src/bin/other.alu", "fn main() -> Unit {}");
    std::thread::scope(|s| {
        for bin in ["app", "other"] {
            s.spawn(move || {
                ok(dir, &["check", "--bin", bin]);
            });
        }
    });
    ok(dir, &["check", "--locked"]);
}

#[test]
fn refuses_transitive_host_tools_before_execution_and_reports_both_paths() {
    let tmp = setup();
    let dir = tmp.path();
    checksum(
        dir,
        "checksum",
        1,
        "generated=['dep:generator']\n[dependencies]\ngenerator={path='../generator',optional=true}",
    );
    write(dir, "generator/Cargo.toml", &manifest("generator"));
    write(dir, "generator/src/lib.rs", "");
    let marker = dir.join("ran");
    write(
        dir,
        "generator/build.rs",
        &format!("fn main() {{ std::fs::write({marker:?}, b\"ran\").unwrap(); }}"),
    );
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared")
            + "[rust.dependencies]\nplain={package='my-checksum',path='../checksum'}"),
    );
    ok(dir, &["check", "--workspace"]);
    let old = fs::read(dir.join("alunan.lock")).unwrap();
    let app = fs::read_to_string(dir.join("app/alunan.toml")).unwrap();
    write(
        dir,
        "app/alunan.toml",
        &(app
            + "\n[rust.dependencies]\nfast={package='my-checksum',path='../checksum',features=['generated']}"),
    );
    for action in ["check", "build", "run", "explain"] {
        let mut args = vec![action, "-p", "app"];
        if action == "explain" {
            args.push("--host");
        }
        let out = command(dir, &args);
        let error = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{error}");
        for expected in [
            "rust.dependencies.plain",
            "rust.dependencies.fast",
            "generated",
            "generator 1.0.0",
            "build script",
        ] {
            assert!(error.contains(expected), "{action}: {error}");
        }
        assert!(!marker.exists());
        assert_eq!(old, fs::read(dir.join("alunan.lock")).unwrap());
    }
    fs::remove_file(dir.join("generator/build.rs")).unwrap();
    write(
        dir,
        "generator/Cargo.toml",
        &(manifest("generator") + "[lib]\nproc-macro=true"),
    );
    for action in ["check", "build", "run"] {
        err(dir, &[action, "-p", "app"], "procedural macro");
    }
}

#[test]
fn invalid_edges_point_at_the_alunan_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    checksum(dir, "checksum", 1, "");
    for dep in [
        "{path='checksum',version='1'}",
        "{package='wrong',path='checksum'}",
        "{path='checksum',git='unavailable'}",
        "'bad version'",
    ] {
        application(dir, dep);
        err(dir, &["check"], "checksums");
        assert!(!dir.join("alunan.lock").exists());
    }
    write(dir, "tool/Cargo.toml", &manifest("tool"));
    write(dir, "tool/src/main.rs", "fn main() {}");
    application(dir, "{package='tool',path='tool'}");
    err(dir, &["check"], "library target");
}

#[test]
fn rust_imports_require_a_direct_edge_in_the_declaring_package() {
    let tmp = setup();
    let dir = tmp.path();
    let no_cargo = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env("PATH", "")
        .args(["check", "--workspace"])
        .output()
        .unwrap();
    assert!(
        no_cargo.status.success(),
        "{}",
        String::from_utf8_lossy(&no_cargo.stderr)
    );
    checksum(dir, "checksum", 1, "");
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared")
            + "[rust.dependencies]\nchecksums={package='my-checksum',path='../checksum'}"),
    );
    for mode in ["foreign", "reviewed"] {
        let import = format!("use {mode} rust::checksums::hash;");
        write(
            dir,
            "app/src/main.alu",
            &format!("mod nested {{\n{import}\n}}\nfn main() -> Unit {{}}"),
        );
        err(
            dir,
            &["check", "-p", "app"],
            "main.alu:2: declare rust.dependencies.checksums",
        );
        write(dir, "standalone.alu", &import);
        err(
            dir,
            &["check", "standalone.alu"],
            "Rust imports require a package",
        );
    }
}

#[test]
fn target_specific_generators_are_checked_without_changing_the_locked_solution() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    checksum(
        dir,
        "checksum",
        1,
        "[target.'cfg(target_arch = \"arm\")'.dependencies]\ngenerator={path='../generator'}",
    );
    write(dir, "generator/Cargo.toml", &manifest("generator"));
    write(dir, "generator/src/lib.rs", "");
    write(dir, "generator/build.rs", "fn main() { panic!() }");
    application(dir, "{package='my-checksum',path='checksum'}");
    ok(dir, &["check"]);
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    err(
        dir,
        &["check", "--target", "thumbv6m-none-eabi", "--locked"],
        "build script",
    );
    assert_eq!(lock, fs::read(dir.join("alunan.lock")).unwrap());
    application(dir, "{package='my-checksum',path='checksum',runtime='std'}");
    err(
        dir,
        &["check", "--target", "thumbv6m-none-eabi"],
        "Rust std is unavailable",
    );
}

const COMMAND: &str = include_str!("../../examples/rust-checksum/src/main.alu");
const LIB: &str = include_str!("../../examples/rust-checksum/checksums/src/lib.rs");

fn checksum_command() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "alunan.toml",
        include_str!("../../examples/rust-checksum/alunan.toml"),
    );
    write(
        dir,
        "checksums/Cargo.toml",
        include_str!("../../examples/rust-checksum/checksums/Cargo.toml"),
    );
    write(dir, "src/main.alu", COMMAND);
    write(dir, "checksums/src/lib.rs", LIB);
    tmp
}

#[test]
fn rust_checksum_borrows_a_slice_and_rebuilds_an_edited_path_dependency() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let host = report(dir, &[]);
    assert!(host.contains(
        "rust::checksums::digest as fn(Bytes) -> u32 needs Foreign<rust::checksums>, Abort, Stall"
    ), "{host}");
    assert_eq!(host, report(dir, &["--locked"]));
    let sources = Path::new(
        host.lines()
            .find_map(|line| line.strip_prefix("Generated Rust sources "))
            .unwrap(),
    );
    assert!(
        fs::read_to_string(sources.join("lib.rs"))
            .unwrap()
            .contains("from_raw_parts")
    );
    let adapter = sources.join("alunan_adapter_0/lib.rs");
    assert!(
        fs::read_to_string(&adapter)
            .unwrap()
            .contains("alu_checksums::r#digest")
    );
    fs::write(adapter, "compile_error!(\"edited inspection copy\");").unwrap();
    ok(dir, &["run", "--locked"]);
    assert!(
        !fs::read_dir(dir.join("target/rust")).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".tmp"))
    );
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    write(
        dir,
        "checksums/src/lib.rs",
        &LIB.replace("let mut sum = 0u32", "let mut sum = 1u32"),
    );
    assert_eq!(command(dir, &["run", "--locked"]).status.code(), Some(1));
    assert_eq!(lock, fs::read(dir.join("alunan.lock")).unwrap());
    write(
        dir,
        "src/main.alu",
        &COMMAND.replace(
            "    if checksum(data)",
            "    bytes[1] = 4u8;\n    if checksum(data)",
        ),
    );
    err(dir, &["check", "--locked"], "borrow");
}

#[test]
fn rust_effects_require_the_exact_dependency_abort_and_stall() {
    let tmp = checksum_command();
    let dir = tmp.path();
    for (change, reason) in [
        (
            COMMAND.replacen("Foreign<rust::checksums>, ", "", 1),
            "requires Foreign<rust::checksums>",
        ),
        (COMMAND.replacen("Abort, ", "", 1), "requires Abort"),
        (COMMAND.replacen(", Stall", "", 1), "requires Stall"),
        (
            COMMAND.replace("-> Int needs Foreign<rust::checksums>, ", "-> Int needs "),
            "requires Foreign<rust::checksums>",
        ),
        (
            COMMAND.replace("Stall {", "Stall forbids Wait {"),
            "cannot establish an execution restriction",
        ),
        (
            COMMAND.replace(
                "use foreign rust::checksums::digest;",
                "use reviewed rust::checksums::other as digest;",
            ),
            "no matching admission",
        ),
    ] {
        write(dir, "src/main.alu", &change);
        err(dir, &["check"], reason);
    }
    write(dir, "src/main.alu", COMMAND);
    err(
        dir,
        &["check", "--target", "wasm32-wasip2"],
        "does not admit ambient Rust execution",
    );
}

#[test]
fn rust_discovery_respects_visibility_features_and_actual_call_types() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let lib = format!(
        "{LIB}\n#[cfg(doc)] pub fn phantom(_: &[u8])->u32 {{ 1 }}\npub unsafe fn unchecked(_: &[u8])->u32 {{ 1 }}\npub fn retain(_: &'static [u8])->u32 {{ 2 }}\npub fn wide(_: &[u8])->u64 {{ 3 }}\npub mod names {{ pub use super::sum::hash as first; pub use super::sum::hash as second; }}\npub use names::*;"
    );
    write(dir, "checksums/src/lib.rs", &lib);
    write(
        dir,
        "src/main.alu",
        &COMMAND.replace("::digest;", "::first as digest;"),
    );
    ok(dir, &["run"]);
    write(
        dir,
        "src/main.alu",
        &COMMAND.replace("::digest;", "::phantom as digest;"),
    );
    let result = command(dir, &["check", "--locked"]);
    assert_eq!(result.status.code(), Some(2));
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(
        error.contains("E0425") && error.contains("src/main.alu:1"),
        "{error}"
    );
    let sources = Path::new(
        error
            .lines()
            .find_map(|line| line.strip_prefix("Generated Rust sources "))
            .unwrap(),
    );
    assert!(
        fs::read_to_string(sources.join("alunan_adapter_0/lib.rs"))
            .unwrap()
            .contains("alu_checksums::r#phantom")
    );
    for (item, reason) in [
        ("sum::hash", "no public Rust item sum"),
        ("unchecked", "safe Rust fn"),
        ("retain", "safe Rust fn"),
        ("wide", "safe Rust fn"),
    ] {
        write(
            dir,
            "src/main.alu",
            &COMMAND.replace("::digest;", &format!("::{item} as digest;")),
        );
        err(dir, &["check", "--locked"], reason);
    }
    write(dir, "src/main.alu", COMMAND);
    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    write(
        dir,
        "alunan.toml",
        &manifest.replace(", features = [\"digest\"]", ""),
    );
    err(dir, &["check"], "no public Rust item digest");
}

#[test]
fn rust_runtime_is_checked_even_when_the_imported_body_appears_pure() {
    let tmp = checksum_command();
    let dir = tmp.path();
    write(dir, "checksums/src/lib.rs", &LIB.replace("#![no_std]", ""));
    err(dir, &["check"], "Rust unit");
    write(
        dir,
        "checksums/src/lib.rs",
        &LIB.replace("#![no_std]", "#![no_std]\nextern crate alloc;"),
    );
    err(dir, &["check"], "Rust unit");
}

#[test]
fn rust_review_requires_the_exact_implementation_even_with_an_unchanged_lock() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let reviewed = COMMAND
        .replace("use foreign", "use reviewed")
        .replace(" needs Foreign<rust::checksums>, Abort, Stall", "");
    write(dir, "src/main.alu", &reviewed);
    let host = report(dir, &[]);
    assert!(host.contains("reviewed byte-sum v1"), "{host}");
    assert_eq!(host, report(dir, &["--locked"]));
    ok(dir, &["run", "--locked"]);
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    write(
        dir,
        "checksums/src/lib.rs",
        &LIB.replace("let mut sum = 0u32", "let mut sum = 1u32"),
    );
    for step in ["check", "build", "run"] {
        err(dir, &[step, "--locked"], "no matching admission");
    }
    fs::remove_dir_all(dir.join("target")).unwrap();
    err(dir, &["check", "--locked"], "no matching admission");
    assert_eq!(lock, fs::read(dir.join("alunan.lock")).unwrap());
    write(dir, "checksums/src/lib.rs", LIB);
    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    write(
        dir,
        "alunan.toml",
        &manifest.replace(", features", ", default-features = true, features"),
    );
    err(dir, &["check"], "no matching admission");
}

#[test]
fn rust_effect_on_a_different_instance_does_not_authorize_the_call() {
    let tmp = checksum_command();
    let dir = tmp.path();
    checksum(dir, "other", 2, "");
    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    write(
        dir,
        "alunan.toml",
        &(manifest + "\nother = {package='my-checksum', path='other'}\n"),
    );
    write(
        dir,
        "src/main.alu",
        &COMMAND.replace("Foreign<rust::checksums>", "Foreign<rust::other>"),
    );
    err(dir, &["check"], "requires Foreign<rust::checksums>");
}

#[test]
fn rust_effect_tracks_the_instance_through_library_and_manifest_aliases() {
    let tmp = setup();
    let dir = tmp.path();
    checksum(dir, "first", 1, "");
    checksum(dir, "second", 2, "");
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared") + "[rust.dependencies]\nsums={package='my-checksum',path='../first'}"),
    );
    write(
        dir,
        "shared/src/lib.alu",
        r#"use foreign rust::sums::hash;
pub fn sum(data: Bytes) -> u32 needs Foreign<rust::sums>, Abort, Stall { hash(data) }
"#,
    );
    let app = manifest("app")
        + "[dependencies]\napi={path='../shared',package='shared'}\n[rust.dependencies]\nchecksums={package='my-checksum',path='../first'}";
    write(dir, "app/alunan.toml", &app);
    write(
        dir,
        "app/src/main.alu",
        r#"use api::sum as checksum;
fn main() -> Int needs Foreign<rust::checksums>, Abort, Stall {
    if checksum(b"abc") != 294u32 { return 1; }
    0
}"#,
    );
    ok(dir, &["run", "-p", "app"]);
    write(
        dir,
        "app/alunan.toml",
        &app.replace("../first", "../second"),
    );
    err(dir, &["check", "-p", "app"], "requires Foreign<rust::sums>");
}

#[test]
fn rust_panics_abort_the_child_without_returning_into_alunan() {
    use std::os::unix::process::ExitStatusExt;
    let tmp = checksum_command();
    let dir = tmp.path();
    write(
        dir,
        "checksums/src/lib.rs",
        "#![no_std]\npub fn digest(_: &[u8]) -> u32 { panic!() }",
    );
    let child = command(dir, &["run"]);
    assert_eq!(
        child.status.signal(),
        Some(6),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn rust_logging_invalidates_review_and_fails_the_native_import_check() {
    let tmp = checksum_command();
    let dir = tmp.path();
    write(
        dir,
        "checksums/src/lib.rs",
        &LIB.replace(
            "        let mut sum = 0u32;",
            r#"        extern "C" { fn putchar(ch: i32) -> i32; }
        unsafe { putchar(65); }
        let mut sum = 0u32;"#,
        ),
    );
    write(
        dir,
        "src/main.alu",
        &COMMAND.replace("use foreign", "use reviewed"),
    );
    err(dir, &["check"], "no matching admission");
    write(dir, "src/main.alu", COMMAND);
    assert!(report(dir, &["--locked"]).contains("needs Foreign<rust::checksums>, Abort, Stall"));
    write(dir, "output", "previous build");
    err(
        dir,
        &["build", "--locked", "-o", "output"],
        "unexpected native import putchar",
    );
    assert_eq!(
        fs::read_to_string(dir.join("output")).unwrap(),
        "previous build"
    );
}

#[test]
fn rust_sees_the_same_byte_at_overlapping_slice_offsets() {
    let tmp = checksum_command();
    let dir = tmp.path();
    // Compare addresses only while the original array is still live.
    write(
        dir,
        "checksums/src/lib.rs",
        r#"#![no_std]
use core::sync::atomic::{AtomicUsize, Ordering};
static SECOND: AtomicUsize = AtomicUsize::new(0);

pub fn remember(data: &[u8]) -> u32 {
    SECOND.store(data[1..].as_ptr().addr(), Ordering::Relaxed);
    u32::from(data[1])
}

pub fn compare(data: &[u8]) -> u32 {
    if data.as_ptr().addr() == SECOND.swap(0, Ordering::Relaxed) {
        u32::from(data[0])
    } else {
        0
    }
}"#,
    );
    write(
        dir,
        "src/main.alu",
        r#"use foreign rust::checksums::{remember, compare};

fn main() -> Int needs Foreign<rust::checksums>, Abort, Stall {
    let mut bytes = [0u8; 5];
    bytes[2] = 41u8;
    if remember(&bytes[1..4]) != 41u32 { return 1; }
    bytes[2] = 42u8;
    if compare(&bytes[2..5]) != 42u32 { return 2; }
    0
}"#,
    );
    ok(dir, &["run"]);
}

fn hex_command() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (name, source) in [
        (
            "alunan.toml",
            include_str!("../../examples/rust-hex/alunan.toml"),
        ),
        (
            "alunan.lock",
            include_str!("../../examples/rust-hex/alunan.lock"),
        ),
        (
            "codec/Cargo.toml",
            include_str!("../../examples/rust-hex/codec/Cargo.toml"),
        ),
        (
            "codec/src/lib.rs",
            include_str!("../../examples/rust-hex/codec/src/lib.rs"),
        ),
        (
            "src/main.alu",
            include_str!("../../examples/rust-hex/src/main.alu"),
        ),
    ] {
        write(dir, name, source);
    }
    tmp
}

#[test]
fn rust_option_u8_keeps_every_byte_distinct_from_none_and_requires_foreign_authority() {
    let tmp = hex_command();
    let dir = tmp.path();
    let lib = r#"#![no_std]
pub fn first(b: &[u8]) -> Option<u8> { b.first().copied() }"#;
    let source = r#"use foreign rust::hex::first;

fn check(data: Bytes) -> Bool needs Foreign<rust::hex>, Abort, Stall {
    let saved = first(data);
    let present = if let Some(byte) = &saved {
        if data.len() == 0 { return false; }
        byte == data[0]
    } else { false };
    let Some(value) = move saved else { return data.len() == 0 && !present; };
    if data.len() == 0 { return false; }
    present && value == data[0]
}

fn main() -> Int needs Foreign<rust::hex>, Abort, Stall {
    if !check(b"") { return 1; }
    if !check(b"\0a") { return 2; }
    if !check(b"\xff") { return 3; }
    if !check(b"AZ") { return 4; }
    0
}"#;
    write(dir, "codec/src/lib.rs", lib);
    write(dir, "src/main.alu", source);
    ok(dir, &["check", "--locked"]);
    let host = report(dir, &["--locked"]);
    assert!(
        host.contains(
            "rust::hex::first as fn(Bytes) -> Option<u8> needs Foreign<rust::hex>, Abort, Stall"
        ),
        "{host}"
    );
    assert!(host.contains("Rust core runtime"), "{host}");
    ok(dir, &["run", "--locked"]);
    for (removed, reason) in [
        ("Foreign<rust::hex>, ", "requires Foreign<rust::hex>"),
        ("Abort, ", "requires Abort"),
        (", Stall", "requires Stall"),
    ] {
        write(dir, "src/main.alu", &source.replacen(removed, "", 1));
        err(dir, &["check", "--locked"], reason);
    }
    write(
        dir,
        "src/main.alu",
        &source.replace("use foreign", "use reviewed"),
    );
    err(dir, &["check", "--locked"], "no matching admission");
}

#[test]
fn rust_option_u8_checks_the_resolved_enum_and_compiled_signature() {
    let tmp = hex_command();
    let dir = tmp.path();
    write(
        dir,
        "src/main.alu",
        r#"use foreign rust::hex::first;
fn main() -> Int needs Foreign<rust::hex>, Abort, Stall {
    let saved = first(b"");
    let Some(value) = move saved else { return 0; };
    1
}"#,
    );
    for (body, reason) in [
        (
            "pub enum Option<T> { Some(T), None } pub fn first(_: &[u8]) -> Option<u8> { Option::None }",
            "safe Rust fn",
        ),
        (
            "pub fn first(_: &[u8]) -> Option<u32> { None }",
            "safe Rust fn",
        ),
        (
            "#[cfg(doc)] pub fn first(_: &[u8]) -> Option<u8> { None }\n#[cfg(not(doc))] pub fn first(_: &[u8]) -> Option<u16> { None }",
            "E0308",
        ),
    ] {
        write(dir, "codec/src/lib.rs", &format!("#![no_std]\n{body}"));
        err(dir, &["check", "--locked"], reason);
    }
}

#[test]
fn rust_decoder_preserves_the_mutated_prefix_and_propagates_the_bad_offset() {
    let tmp = hex_command();
    let dir = tmp.path();
    let host = report(dir, &["--locked"]);
    assert!(
        host.contains("rust::hex::decode as fn(&mut [u8]) -> Result<u32, RustError>"),
        "{host}"
    );
    ok(dir, &["run", "--locked"]);
    let source = fs::read_to_string(dir.join("src/main.alu")).unwrap();
    write(
        dir,
        "src/main.alu",
        &source.replace("offset != 3u32", "offset != 2u32"),
    );
    assert_eq!(command(dir, &["run", "--locked"]).status.code(), Some(6));
}

#[test]
fn rust_mutation_conflicts_with_live_views_on_both_return_paths() {
    let tmp = hex_command();
    let dir = tmp.path();
    let program = r#"use foreign rust::hex::decode;
fn main() -> Int needs Foreign<rust::hex>, Abort, Stall {
    let mut bytes = [0u8; 8];
    let retained = &bytes[0..4];
    match decode(&mut bytes[4..8]) {
        Ok(_) => 1,
        Err(_) => { if retained[0] == 0u8 { 0 } else { 2 } },
    }
}"#;
    write(dir, "src/main.alu", program);
    ok(dir, &["run", "--locked"]);
    for arg in ["&mut bytes", "&mut bytes[3..8]"] {
        let overlap = program.replace("&mut bytes[4..8]", arg);
        write(dir, "src/main.alu", &overlap);
        err(dir, &["check", "--locked"], "borrow");
        let success = overlap
            .replace(
                "Ok(_) => 1",
                "Ok(_) => { if retained[0] == 0u8 { 1 } else { 2 } }",
            )
            .replace(
                "Err(_) => { if retained[0] == 0u8 { 0 } else { 2 } }",
                "Err(_) => 0",
            );
        write(dir, "src/main.alu", &success);
        err(dir, &["check", "--locked"], "borrow");
    }
    write(
        dir,
        "src/main.alu",
        &program.replace("&mut bytes[4..8]", "retained"),
    );
    err(dir, &["check", "--locked"], "expected `&mut`");
}

#[test]
fn rust_result_preserves_zero_and_max_codes_on_the_error_path() {
    let tmp = hex_command();
    let dir = tmp.path();
    write(
        dir,
        "codec/src/lib.rs",
        r#"#![no_std]
pub fn read(data: &[u8]) -> Result<u32, u32> {
    match data { [] => Err(0), [0] => Err(u32::MAX), _ => Ok(u32::MAX) }
}
pub fn clear(data: &mut [u8]) -> u32 {
    data.fill(0);
    data.len() as u32
}"#,
    );
    let source = r#"use core::rust::RustError;
use foreign rust::hex::{read, clear};

fn main() -> Int needs Foreign<rust::hex>, Abort, Stall {
    let mut bytes = [1u8; 1];
    match read(&bytes[0..1]) {
        Ok(value) => { if value != 4294967295u32 { return 1; } },
        Err(_) => { return 2; },
    };
    if clear(&mut bytes) != 1u32 { return 3; }
    match read(&bytes[0..1]) {
        Ok(_) => { return 4; },
        Err(RustError.Code(code)) => { if code != 4294967295u32 { return 5; } },
    };
    match read(b"") {
        Ok(_) => 6,
        Err(RustError.Code(code)) => { if code == 0u32 { 0 } else { 7 } },
    }
}"#;
    write(dir, "src/main.alu", source);
    ok(dir, &["run", "--locked"]);
    write(
        dir,
        "src/main.alu",
        &source.replace(
            "if code == 0u32 { 0 } else { 7 }",
            "if bytes[1] == 0u8 { 0 } else { 7 }",
        ),
    );
    err(dir, &["check", "--locked"], "index");
}

#[test]
fn rust_array_arguments_copy_only_the_proved_number_of_bytes() {
    let tmp = hex_command();
    let dir = tmp.path();
    let codec = r#"#![no_std]
pub fn word(mut bytes: [u8; 4]) -> u32 {
    bytes.reverse();
    u32::from_be_bytes(bytes)
}

pub fn empty(_: [u8; 0]) -> Result<u32, u32> {
    Err(17)
}"#;
    let caller = r#"use core::rust::RustError;
use foreign rust::hex::{word, empty};

fn readWord(bytes: Bytes) -> u32 needs Foreign<rust::hex>, Abort, Stall {
    if bytes.len() != 4 { return 0u32; }
    word(bytes)
}

fn main() -> Int needs Foreign<rust::hex>, Abort, Stall {
    let mut buf = [0u8; 6];
    buf[1] = 1u8;
    buf[4] = 2u8;
    let input = &buf[1..5];
    if readWord(input) != 33554433u32 { return 1; }
    if input[0] != 1u8 || input[3] != 2u8 { return 2; }
    if readWord(b"abc") != 0u32 { return 3; }
    match empty(b"") {
        Ok(_) => 4,
        Err(RustError.Code(value)) => { if value == 17u32 { 0 } else { 5 } },
    }
}"#;
    write(dir, "codec/src/lib.rs", codec);
    write(dir, "src/main.alu", caller);
    let host = report(dir, &["--locked"]);
    assert!(
        host.contains("rust::hex::word as fn({ b: Bytes | b.len() == 4 }) -> u32"),
        "{host}"
    );
    ok(dir, &["run", "--locked"]);
    for guard in ["bytes.len() < 4", "bytes.len() > 4", "false"] {
        write(
            dir,
            "src/main.alu",
            &caller.replace("bytes.len() != 4", guard),
        );
        err(dir, &["check", "--locked"], "takes [u8; 4] by value");
    }
    write(
        dir,
        "src/main.alu",
        &caller.replace("empty(b\"\")", "empty(b\"x\")"),
    );
    err(dir, &["build", "--locked"], "takes [u8; 0] by value");

    write(dir, "src/main.alu", caller);
    let changed = codec
        .replace("[u8; 4]", "[u8; 3]")
        .replace("u32::from_be_bytes(bytes)", "u32::from(bytes[0])");
    write(dir, "codec/src/lib.rs", &changed);
    err(dir, &["run", "--locked"], "takes [u8; 3] by value");
    write(
        dir,
        "codec/src/lib.rs",
        &changed.replace("[u8; 3]", "[u16; 3]"),
    );
    err(dir, &["check", "--locked"], "safe Rust fn");
}

#[test]
fn rust_array_results_write_exactly_the_destination_on_success() {
    let tmp = hex_command();
    let dir = tmp.path();
    let codec = r#"#![no_std]
pub fn reverse(mut bytes: [u8; 3]) -> [u8; 3] {
    bytes.reverse();
    bytes
}

pub fn pair(bytes: &mut [u8]) -> Result<[u8; 2], u32> {
    bytes[0] += 1;
    if bytes[0] == 2 { return Err(17); }
    Ok([bytes[0], bytes[1]])
}

pub fn first(bytes: &[u8]) -> Result<[u8; 1], u32> {
    bytes.first().map(|&b| [b]).ok_or(42)
}

pub fn empty(bytes: &mut [u8]) -> [u8; 0] {
    bytes[0] = 9;
    []
}"#;
    let caller = r#"use core::rust::RustError;
use foreign rust::hex::{reverse, pair, first, empty};

fn takeFirst(input: Bytes, dest: &mut [u8]) -> Result<Unit, RustError>
    needs Foreign<rust::hex>, Abort, Stall {
    if dest.len() != 1 { return Err(RustError.Code(1u32)); }
    first(input, &mut dest)?;
    Ok(())
}

fn main() -> Int needs Foreign<rust::hex>, Abort, Stall {
    let mut buf = [7u8; 8];
    buf[0] = 1u8;
    buf[1] = 2u8;
    buf[2] = 3u8;
    reverse(&buf[0..3], &mut buf[3..6]);
    if buf[2] != 3u8 || buf[3] != 3u8 || buf[4] != 2u8 || buf[5] != 1u8 || buf[6] != 7u8 { return 1; }
    match pair(&mut buf[0..2], &mut buf[2..4]) {
        Ok(_) => { return 2; },
        Err(RustError.Code(code)) => { if code != 17u32 { return 3; } },
    };
    if buf[0] != 2u8 || buf[2] != 3u8 || buf[3] != 3u8 { return 4; }
    match pair(&mut buf[0..2], &mut buf[2..4]) {
        Ok(_) => {},
        Err(_) => { return 5; },
    };
    if buf[0] != 3u8 || buf[2] != 3u8 || buf[3] != 2u8 { return 6; }
    empty(&mut buf[0..1], &mut buf[8..8]);
    if buf[0] != 9u8 { return 7; }
    match takeFirst(&buf[0..1], &mut buf[7..8]) {
        Ok(_) => {},
        Err(_) => { return 8; },
    };
    match takeFirst(b"", &mut buf[7..8]) {
        Ok(_) => 9,
        Err(RustError.Code(code)) => { if code == 42u32 && buf[7] == 9u8 { 0 } else { 10 } },
    }
}"#;
    write(dir, "codec/src/lib.rs", codec);
    write(dir, "src/main.alu", caller);
    let host = report(dir, &["--locked"]);
    assert!(host.contains("rust::hex::pair as fn(&mut [u8], { out: &mut [u8] | out.len() == 2 }) -> Result<Unit, RustError>"), "{host}");
    ok(dir, &["run", "--locked"]);
    for (from, to, reason) in [
        ("dest.len() != 1", "dest.len() < 1", "returns [u8; 1]"),
        ("&mut buf[3..6]", "&mut buf[3..5]", "returns [u8; 3]"),
        ("&mut buf[3..6]", "&mut buf[3..7]", "returns [u8; 3]"),
        ("&mut buf[3..6]", "&mut buf[2..5]", "borrow"),
        ("&mut buf[2..4]", "&mut buf[1..3]", "borrow"),
        ("&mut buf[8..8]", "&mut buf[7..8]", "returns [u8; 0]"),
        ("&mut buf[3..6]", "&buf[3..6]", "expected `&mut`"),
        (", &mut buf[3..6]", "", "expects fn"),
    ] {
        write(dir, "src/main.alu", &caller.replace(from, to));
        err(dir, &["check", "--locked"], reason);
    }
    write(dir, "src/main.alu", caller);
    write(
        dir,
        "codec/src/lib.rs",
        &codec.replace("-> [u8; 0]", "-> [u16; 0]"),
    );
    err(dir, &["build", "--locked"], "safe Rust fn");
}

#[test]
fn rust_api_edits_recheck_the_call_even_when_the_lock_is_unchanged() {
    let tmp = hex_command();
    let dir = tmp.path();
    ok(dir, &["check", "--locked"]);
    for (source, reason) in [
        ("pub fn decode(_: &mut [u8]) -> u32 { 0 }", "Result"),
        (
            "pub fn decode(_: &[u8]) -> Result<u32, u32> { Ok(0) }",
            "rust::hex::decode expects shared Bytes",
        ),
        (
            "pub fn decode(_: &mut [u8]) -> Result<u32, u64> { Err(1) }",
            "safe Rust fn",
        ),
        (
            "pub enum Result<A, B> { Ok(A), Err(B) }\npub fn decode(_: &mut [u8]) -> Result<u32, u32> { Result::Ok(0) }",
            "safe Rust fn",
        ),
        (
            "pub fn decode(_: &'static mut [u8]) -> Result<u32, u32> { Ok(0) }",
            "safe Rust fn",
        ),
    ] {
        write(dir, "codec/src/lib.rs", &format!("#![no_std]\n{source}"));
        err(dir, &["check", "--locked"], reason);
    }
}

const HEAP_SUM: &str = r#"#![no_std]
extern crate alloc;
use alloc::boxed::Box;

#[repr(align(128))]
struct Sum(u32);

pub fn digest(data: &[u8]) -> u32 {
    let mut counter = core::hint::black_box(Box::new(Sum(0)));
    if (&*counter as *const Sum as usize) % 128 != 0 { return u32::MAX; }
    for &byte in data { counter.0 += u32::from(byte); }
    counter.0
}
"#;

#[test]
fn rust_alloc_requires_both_the_dependency_ceiling_and_the_root_provider() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let original = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let allowed = original.replace("features =", "runtime = 'alloc', features =");
    let with_provider = |m: &str| {
        m.replace(
            "[rust.dependencies]",
            "[rust]\nallocator = 'system'\n[rust.dependencies]",
        )
    };
    write(dir, "checksums/src/lib.rs", HEAP_SUM);
    write(dir, "alunan.toml", &with_provider(&original));
    err(dir, &["check"], "needs alloc under a core ceiling");
    write(dir, "alunan.toml", &with_provider(&allowed));
    let host = report(dir, &[]);
    assert!(
        host.contains("Rust alloc runtime, system allocator"),
        "{host}"
    );
    ok(dir, &["run", "--locked"]);
    write(dir, "alunan.toml", &allowed);
    for command in ["check", "build", "run"] {
        err(
            dir,
            &[command, "--locked"],
            "Rust alloc requires rust.allocator",
        );
    }
    write(dir, "alunan.toml", &with_provider(&allowed));
    write(dir, "checksums/src/lib.rs", LIB);
    let host = report(dir, &["--locked"]);
    assert!(host.contains("Rust core runtime"), "{host}");
    assert!(!host.contains("Rust alloc runtime"), "{host}");
    write(dir, "checksums/src/lib.rs", &LIB.replace("#![no_std]", ""));
    err(dir, &["check", "--locked"], "Rust unit");
}

#[test]
fn rust_alloc_checks_all_paths_to_a_shared_feature_unified_unit() {
    let tmp = setup();
    let dir = tmp.path();
    checksum(dir, "first", 1, "");
    write(
        dir,
        "first/src/lib.rs",
        r#"#![no_std]
#[cfg(feature="fast")] extern crate alloc;
pub fn hash(_: &[u8]) -> u32 { 0 }
"#,
    );
    write(
        dir,
        "shared/alunan.toml",
        &(manifest("shared")
            + "[rust]\nallocator='system'\n[rust.dependencies]\nsums={package='my-checksum',path='../first',runtime='alloc',features=['fast']}"),
    );
    write(
        dir,
        "shared/src/lib.alu",
        r#"use foreign rust::sums::hash;
pub fn sum(data: Bytes) -> u32 needs Foreign<rust::sums>, Abort, Stall { hash(data) }
"#,
    );
    let app = manifest("app")
        + "[dependencies]\napi={path='../shared',package='shared'}\n[rust.dependencies]\nchecksums={package='my-checksum',path='../first'}";
    write(dir, "app/alunan.toml", &app);
    write(
        dir,
        "app/src/main.alu",
        r#"use api::sum;
fn main() -> Int needs Foreign<rust::checksums>, Abort, Stall {
    if sum(b"abc") != 0u32 { return 1; }
    0
}"#,
    );
    let out = command(dir, &["check", "-p", "app"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    for path in [
        "rust.dependencies.checksums -> my-checksum 1.0.0 [fast] ceiling core",
        "rust.dependencies.sums -> my-checksum 1.0.0 [fast] ceiling alloc",
    ] {
        assert!(stderr.contains(path), "{stderr}");
    }
    let app = app.replace("path='../first'", "path='../first',runtime='alloc'");
    write(dir, "app/alunan.toml", &app);
    err(
        dir,
        &["check", "-p", "app"],
        "Rust alloc requires rust.allocator",
    );
    write(
        dir,
        "app/alunan.toml",
        &(app + "\n[rust]\nallocator='system'"),
    );
    ok(dir, &["run", "-p", "app", "--locked"]);
}

#[test]
fn rust_alloc_attributes_a_transitive_requirement_separately_from_a_reviewed_neighbor() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let original = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let app = original.replace(
        "[rust.dependencies]",
        "[rust]\nallocator = 'system'\n[rust.dependencies]",
    ) + "\ncodec={path='codec'}\n";
    write(dir, "alunan.toml", &app);
    write(
        dir,
        "codec/Cargo.toml",
        &(manifest("codec") + "edition='2021'\n[dependencies]\nworker={path='../worker'}"),
    );
    write(
        dir,
        "codec/src/lib.rs",
        "#![no_std]\npub fn digest(bytes: &[u8]) -> u32 { worker::digest(bytes) }",
    );
    write(
        dir,
        "worker/Cargo.toml",
        &(manifest("worker") + "edition='2021'\n"),
    );
    write(dir, "worker/src/lib.rs", HEAP_SUM);
    write(
        dir,
        "src/main.alu",
        r#"use reviewed rust::checksums::digest;
use foreign rust::codec::digest as owned;
fn main() -> Int needs Foreign<rust::codec>, Abort, Stall {
    if owned(b"ABC") == digest(b"ABC") { 0 } else { 1 }
}"#,
    );
    err(
        dir,
        &["check"],
        "rust.dependencies.codec -> codec 1.0.0 [] -> worker 1.0.0 [] ceiling core",
    );
    write(
        dir,
        "alunan.toml",
        &app.replace("path='codec'", "path='codec', runtime='alloc'"),
    );
    ok(dir, &["run"]);
    write(
        dir,
        "worker/src/lib.rs",
        &format!(
            r#"{HEAP_SUM}
struct Other;
unsafe impl core::alloc::GlobalAlloc for Other {{
    unsafe fn alloc(&self, _: core::alloc::Layout) -> *mut u8 {{ core::ptr::null_mut() }}
    unsafe fn dealloc(&self, _: *mut u8, _: core::alloc::Layout) {{}}
}}
#[global_allocator]
static OTHER: Other = Other;"#
        ),
    );
    err(dir, &["check", "--locked"], "unsupported allocator");
}

fn owner_command() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in [
        "alunan.toml",
        "alunan.lock",
        "src/main.alu",
        "digest/Cargo.toml",
        "digest/src/lib.rs",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/rust-owner")
            .join(file);
        write(dir.path(), file, &fs::read_to_string(path).unwrap());
    }
    dir
}

#[test]
fn rust_owner_tracks_liveness_on_success_error_and_deferred_exits() {
    let tmp = owner_command();
    let dir = tmp.path();
    let source = fs::read_to_string(dir.join("src/main.alu")).unwrap();
    let host = report(dir, &["--locked"]);
    assert!(
        host.contains("fn(&mut rust::digest::Checksum, Bytes) -> u32"),
        "{host}"
    );
    assert!(host.contains("rust::digest::Checksum.release() needs Foreign<rust::digest>, Abort, Stall, Free<rust::system>"),"{host}");
    ok(dir, &["run", "--locked"]);
    for (before, after, reason) in [
        (
            "empty.release();",
            "",
            "without rust::digest::Checksum.release",
        ),
        (
            "empty.release();",
            "empty.release(); empty.release();",
            "released or moved Rust owner",
        ),
        (
            "empty.release();",
            "empty.release(); discard current(&empty);",
            "released or moved Rust owner",
        ),
        (
            "empty.release();",
            "let alias = copy empty; empty.release();",
            "cannot copy a Rust owner",
        ),
        (
            "empty.release();",
            "let alias = empty; empty.release();",
            "cannot copy a Rust owner",
        ),
        (
            "empty.release();",
            "discard update(&mut empty, b\"a\"); empty.release();",
            "mutable owner",
        ),
        (
            "empty.release();",
            "if drops() == 5u32 { empty.release(); }",
            "without rust::digest::Checksum.release",
        ),
        ("finish(move state)", "finish(state)", "expects move"),
        (
            "finish(move state)",
            "let result = finish(move state); state.release(); move result",
            "released or moved Rust owner",
        ),
        (
            "defer state.release();",
            "",
            "without rust::digest::Checksum.release",
        ),
        (
            "defer state.release();",
            "defer state.release(); state.release();",
            "reserved by defer",
        ),
        (
            "defer state.release();",
            "defer state.release(); discard finish(move state);",
            "reserved by defer",
        ),
        (
            "update(&mut state, tail)",
            "update(&state, tail)",
            "expects &mut",
        ),
        ("Alloc<rust::system>, ", "", "Alloc<rust::system>"),
        ("Free<rust::system>, ", "", "Free<rust::system>"),
        ("Free<rust::system>", "Free", "Free<rust::system>"),
        (
            "empty.release();",
            "empty.release(); match start(b\"x\") { Ok(_) => {}, Err(_) => {}, };",
            "cannot discard a Rust owner",
        ),
    ] {
        write(dir, "src/main.alu", &source.replace(before, after));
        err(dir, &["check", "--locked"], reason);
    }
}

#[test]
fn rust_pattern_borrows_an_owner_and_bytes_and_releases_on_each_find_result() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "alunan.toml",
        r#"[package]
name = "search"
version = "1.0.0"
[rust]
allocator = "system"
native-std = true
[rust.dependencies]
patterns = { path = "patterns", runtime = "std" }"#,
    );
    write(
        dir,
        "patterns/Cargo.toml",
        &(manifest("patterns") + "edition = '2021'\n"),
    );
    let lib = r#"use std::sync::atomic::{AtomicU32, Ordering};
static DROPS: AtomicU32 = AtomicU32::new(0);

pub struct Pattern(u8);

impl Drop for Pattern {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn drops() -> u32 { DROPS.load(Ordering::Relaxed) }

pub fn compile(pattern: &[u8]) -> Result<Pattern, u32> {
    match pattern { [byte] => Ok(Pattern(*byte)), _ => Err(1) }
}

pub fn find(pattern: &Pattern, input: &[u8]) -> Result<u32, u32> {
    // Keep the overflow path reachable with a small input.
    const MAX_OFFSET: usize = 256;
    match input.iter().position(|&b| b == pattern.0) {
        None => Err(2),
        Some(i) if i > MAX_OFFSET => Err(3),
        Some(i) => Ok(i as u32),
    }
}"#;
    let source = r#"use core::rust::RustError;
use foreign rust::patterns::compile;
use foreign rust::patterns::find;
use foreign rust::patterns::drops;

fn search(pattern: Bytes, input: Bytes) -> Result<u32, RustError>
    needs Foreign<rust::patterns>, Alloc<rust::system>, Free<rust::system>, Abort, Stall {
    let compiled = compile(pattern)?;
    defer compiled.release();
    find(&compiled, input)
}

fn hasError(result: Result<u32, RustError>, expected: u32) -> Bool {
    match move result {
        Err(RustError.Code(code)) => code == expected,
        Ok(_) => false,
    }
}

fn main() -> Int needs Foreign<rust::patterns>, Alloc<rust::system>, Free<rust::system>, Abort, Stall {
    if !hasError(search(b"", b""), 1u32) { return 1; }
    if drops() != 0u32 { return 2; }

    let Ok(first) = search(b"\0", b"\0\xff") else { return 3; };
    if first != 0u32 || drops() != 1u32 { return 4; }

    let mut bytes = [0u8; 258];
    bytes[256] = 255u8;
    bytes[257] = 1u8;
    let input = &bytes[0..258];
    let Ok(offset) = search(b"\xff", input) else { return 5; };
    if offset != 256u32 || drops() != 2u32 { return 6; }

    if !hasError(search(b"\0", b"\xff"), 2u32) { return 7; }
    if drops() != 3u32 { return 8; }
    if !hasError(search(b"\x01", input), 3u32) { return 9; }
    if drops() == 4u32 { 0 } else { 10 }
}"#;
    write(dir, "patterns/src/lib.rs", lib);
    write(dir, "src/main.alu", source);
    let child = command(dir, &["run"]);
    assert_eq!(child.status.code(), Some(0), "{child:?}");
    for item in ["compile", "find"] {
        let import = format!("rust::patterns::{item}");
        write(
            dir,
            "src/main.alu",
            &source.replace(
                &format!("use foreign {import}"),
                &format!("use reviewed {import}"),
            ),
        );
        err(
            dir,
            &["check", "--locked"],
            &format!("no matching admission for reviewed Rust import {import}"),
        );
    }
    write(dir, "src/main.alu", source);
    write(
        dir,
        "patterns/src/lib.rs",
        &lib.replace(
            "DROPS.fetch_add(1, Ordering::Relaxed);",
            r#"extern "C" { fn putchar(ch: i32) -> i32; }
        unsafe { putchar(65); }"#,
        ),
    );
    err(
        dir,
        &["build", "--locked"],
        "unexpected native import putchar",
    );
}

#[test]
fn rust_owner_rejects_a_different_version_and_a_pinned_value() {
    let tmp = owner_command();
    let dir = tmp.path();
    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let lib = fs::read_to_string(dir.join("digest/src/lib.rs")).unwrap();
    let caller = r#"use foreign rust::digest::fresh;
use foreign rust::other::current;
fn main() -> Int needs Foreign<rust::digest>, Foreign<rust::other>, Alloc<rust::system>, Free<rust::system>, Abort, Stall {
    let state = fresh();
    discard current(&state);
    state.release();
    0
}"#;
    write(dir, "other/src/lib.rs", &lib);
    write(
        dir,
        "other/Cargo.toml",
        &fs::read_to_string(dir.join("digest/Cargo.toml"))
            .unwrap()
            .replace("0.1.0", "0.2.0"),
    );
    write(
        dir,
        "alunan.toml",
        &format!("{manifest}\nother = {{package='digest',path='other',runtime='alloc'}}"),
    );
    write(dir, "src/main.alu", caller);
    err(
        dir,
        &["check"],
        "expected rust::other::Checksum, found rust::digest::Checksum",
    );
    write(dir, "alunan.toml", &manifest);
    write(
        dir,
        "src/main.alu",
        &caller
            .replace("rust::other::current", "rust::digest::current")
            .replace("Foreign<rust::other>, ", ""),
    );
    write(
        dir,
        "digest/src/lib.rs",
        r#"#![no_std]
pub struct Checksum(core::marker::PhantomPinned);
pub fn fresh() -> Checksum { Checksum(core::marker::PhantomPinned) }
pub fn current(_: &Checksum) -> u32 { 0 }"#,
    );
    err(dir, &["check"], "Unpin");
}

#[test]
fn rust_owner_boxing_requires_authority_even_if_the_dependency_uses_only_core() {
    let tmp = owner_command();
    let dir = tmp.path();
    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    write(
        dir,
        "alunan.toml",
        &manifest.replace("allocator = \"system\"", ""),
    );
    err(dir, &["build", "--locked"], "rust.allocator");
    write(
        dir,
        "alunan.toml",
        &manifest.replace("runtime = \"alloc\"", "runtime = \"core\""),
    );
    err(dir, &["run"], "needs alloc under a core ceiling");
}

const GENERIC_LIB: &str = r#"#![no_std]
pub fn sum<T>(src: T) -> u32 where T: AsRef<[u8]> {
    src.as_ref().iter().map(|&b| u32::from(b)).sum()
}
pub use sum as alias;
pub fn flip<T: AsMut<[u8]>>(mut src: T) -> u32 {
    let bytes = src.as_mut();
    bytes.reverse();
    bytes.len() as u32
}
pub fn width<const N: usize>(_: [u8; N]) -> u32 { N as u32 }
"#;

const GENERIC_COMMAND: &str = r#"use foreign rust::checksums::{
    sum, alias::<Bytes>, flip::<&mut [u8]>,
    width::<2> as pair, width::<3> as triple,
};

fn inner(data: Bytes) -> u32 needs Foreign<rust::checksums>, Abort, Stall {
    sum(data)
}
fn outer(data: Bytes) -> u32 needs Foreign<rust::checksums>, Abort, Stall {
    inner(data)
}
fn main() -> Int needs Foreign<rust::checksums>, Abort, Stall {
    let mut bytes = [0u8; 3];
    bytes[0] = 1u8;
    bytes[2] = 255u8;
    if outer(&bytes[0..3]) != 256u32 { return 1; }
    if alias(b"") != 0u32 { return 2; }
    if flip(&mut bytes) != 3u32 { return 3; }
    if bytes[0] != 255u8 || bytes[2] != 1u8 { return 4; }
    if pair(b"ab") != 2u32 || triple(b"abc") != 3u32 { return 5; }
    0
}"#;

#[test]
fn rust_generic_specializations_share_aliases_and_check_array_lengths() {
    let tmp = checksum_command();
    let dir = tmp.path();
    write(dir, "checksums/src/lib.rs", GENERIC_LIB);
    write(dir, "src/main.alu", GENERIC_COMMAND);
    let host = report(dir, &[]);
    for expected in [
        "sum::<Bytes> as fn(Bytes)",
        "alias::<Bytes> as fn(Bytes)",
        "flip::<&mut [u8]> as fn(&mut [u8])",
        "width::<2>",
        "width::<3>",
    ] {
        assert!(host.contains(expected), "{host}");
    }
    let sources = Path::new(
        host.lines()
            .find_map(|line| line.strip_prefix("Generated Rust sources "))
            .unwrap(),
    );
    let root = fs::read_to_string(sources.join("lib.rs")).unwrap();
    assert_eq!(root.matches("#[no_mangle]").count(), 4, "{root}");
    ok(dir, &["run", "--locked"]);
    for (from, to, reason) in [
        ("width::<2>", "width::<3>", "takes [u8; 3] by value"),
        ("width::<2>", "width", "specify the Rust array length"),
        ("flip::<&mut [u8]>", "flip::<Bytes>", "E0277"),
        (
            "sum, alias",
            "sum::<4>, alias",
            "expected a Rust type argument",
        ),
        (
            "flip(&mut bytes)",
            "flip(b\"abc\")",
            "expected `&mut` and a byte array",
        ),
    ] {
        write(dir, "src/main.alu", &GENERIC_COMMAND.replace(from, to));
        err(dir, &["check", "--locked"], reason);
    }
}

#[test]
fn rust_generic_bounds_and_alias_identity_are_checked_in_the_compiled_crate() {
    let tmp = checksum_command();
    let dir = tmp.path();
    write(dir, "src/main.alu", GENERIC_COMMAND);
    for (from, to, reason) in [
        ("T: AsRef<[u8]>", "T: AsRef<[u8]> + 'static", "'static"),
        (
            "pub use sum as alias;",
            "#[cfg(doc)] pub use sum as alias; #[cfg(not(doc))] pub fn alias<T: AsRef<[u8]>>(_: T) -> u32 { 99 }",
            "E0308",
        ),
        (
            "pub fn sum<T>(src: T)",
            "pub fn sum<T>()",
            "cannot select a Rust type",
        ),
    ] {
        let lib = GENERIC_LIB
            .replace(from, to)
            .replace("src.as_ref().iter().map(|&b| u32::from(b)).sum()", "1");
        write(dir, "checksums/src/lib.rs", &lib);
        err(dir, &["check"], reason);
    }
}

const VISITOR: &str = include_str!("../../examples/rust-checksum/src/bin/visitor.alu");

#[test]
fn rust_visitor_preserves_the_handler_and_rejects_unreviewed_delivery() {
    let tmp = checksum_command();
    let dir = tmp.path();
    write(dir, "src/main.alu", VISITOR);
    let host = report(dir, &[]);
    for fact in [
        "reviewed byte-visitor v1",
        "accumulate -> rust::checksums::visit",
        "main -> rust::checksums::try_visit",
        "same thread",
        "false stops delivery",
        "Rust core runtime",
    ] {
        assert!(host.contains(fact), "{host}");
    }
    ok(dir, &["run", "--locked"]);
    for (from, to, reason) in [
        (
            "use reviewed",
            "use foreign",
            "requires a reviewed synchronous visitor",
        ),
        (
            "needs Progress forbids Suspend",
            "needs Progress",
            "must promise forbids Suspend",
        ),
        (
            "needs Progress forbids Suspend",
            "needs Progress, Panic forbids Suspend",
            "violates NoRaise",
        ),
        (
            "needs Progress forbids Suspend",
            "needs Progress, Abort forbids Suspend",
            "requires Abort",
        ),
        (
            "emit: fn(u32) -> Bool needs E forbids Suspend",
            "emit: fn(u32) -> Bool needs E",
            "must promise forbids Suspend",
        ),
        (
            "fn accept(value: u32) -> Bool forbids Suspend {",
            "fn accept(value: u32) -> Bool {",
            "must promise forbids Suspend",
        ),
        (
            "fn record(&mut self, value: u32) -> Bool forbids Suspend",
            "fn record(&mut self, value: u32) -> Bool needs Suspend forbids Suspend",
            "both needs and forbids Suspend",
        ),
    ] {
        write(dir, "src/main.alu", &VISITOR.replace(from, to));
        err(dir, &["check", "--locked"], reason);
    }
    write(dir, "src/main.alu", VISITOR);
    for changed in [
        LIB.replace("if !emit(value)", "if emit(value)"),
        LIB.replace("FnMut(u32) -> bool", "FnMut(u32) -> bool + 'static"),
        LIB.replace("FnMut(u32) -> bool", "FnMut(u32) -> bool + Send"),
    ] {
        write(dir, "checksums/src/lib.rs", &changed);
        err(dir, &["check", "--locked"], "no matching admission");
    }
}

#[test]
fn rust_visitor_keeps_the_input_and_bound_view_live_through_the_last_callback() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let src = r#"use reviewed rust::checksums::visit;
effect Mark { fn put(value: u32) -> Unit forbids Suspend; }
handler Write(dst: &mut [u8]) implements Mark {
    fn put(value: u32) -> Unit forbids Suspend {
        if dst.len() > 0 { dst[0] = lowByte(value); }
    }
}
fn record(tag: Bytes, value: u32) -> Bool needs Mark forbids Suspend {
    Mark.put(value);
    tag.len() == 0 || value != widenU32(tag[0])
}
fn main() -> Int {
    let mut buf = [0u8; 5];
    buf[0] = 1u8;
    buf[1] = 2u8;
    buf[2] = 3u8;
    buf[3] = 2u8;
    let input = &buf[0..3];
    let tag = &buf[3..4];
    let dst = &mut buf[4..5];
    let total = handle visit(input, bind(record, tag)) with Write(&mut dst);
    buf[0] = 0u8;
    buf[3] = 0u8;
    if total == 3u32 && buf[4] == 2u8 { 0 } else { 1 }
}"#;
    write(dir, "src/main.alu", src);
    ok(dir, &["run"]);
    for range in ["0..1", "3..4"] {
        write(dir, "src/main.alu", &src.replace("4..5", range));
        err(dir, &["check", "--locked"], "borrow");
    }
}

#[test]
fn rust_visitor_checks_nonblocking_promises_for_direct_and_forwarded_callbacks() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let src = r#"use reviewed rust::checksums::visit;
fn take(n: u32) -> Bool forbids Suspend, Wait { n != 1u32 }
fn forward<E: NoRaise>(input: Bytes, emit: fn(u32) -> Bool needs E forbids Suspend, Wait)
    -> u32 needs E forbids Suspend, Wait {
    visit(input, emit)
}
fn main() -> Int forbids Suspend, Wait {
    if visit(b"\x01\x02", take) != 1u32 { return 1; }
    if forward(b"\x02\x01", take) == 3u32 { 0 } else { 2 }
}"#;
    write(dir, "src/main.alu", src);
    ok(dir, &["run"]);
    for change in [
        src.replacen("forbids Suspend, Wait", "forbids Suspend", 1),
        src.replace("needs E forbids Suspend, Wait)", "needs E forbids Suspend)"),
    ] {
        write(dir, "src/main.alu", &change);
        err(dir, &["check", "--locked"], "must promise forbids Wait");
    }
}

#[test]
fn rust_visitor_keeps_a_separate_handler_on_each_alunan_worker() {
    let tmp = checksum_command();
    let dir = tmp.path();
    write(dir, "src/main.alu", include_str!("visitor-workers.alu"));
    ok(dir, &["build", "-o", "workers"]);
    let status = Command::new(dir.join("workers"))
        .env("ALUNAN_THREADS", "all")
        .status()
        .unwrap();
    assert!(status.success());
}

fn rust_std_command(example: &str, library: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = Path::new("examples").join(example);
    for file in [
        "alunan.toml",
        "alunan.lock",
        "src/main.alu",
        &format!("{library}/Cargo.toml"),
        &format!("{library}/src/lib.rs"),
    ] {
        write(
            tmp.path(),
            file,
            &fs::read_to_string(root.join(file)).unwrap(),
        );
    }
    tmp
}

#[test]
fn rust_std_needs_the_target_runtime_and_root_authority_even_under_lock() {
    let tmp = rust_std_command("rust-std", "words");
    let dir = tmp.path();
    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let host = report(dir, &["--locked"]);
    assert!(
        host.contains("Rust std runtime") && host.contains("ceiling std"),
        "{host}"
    );
    ok(dir, &["run", "--locked"]);
    write(
        dir,
        "alunan.toml",
        &manifest.replace("native-std = true", ""),
    );
    for action in ["check", "build", "run"] {
        err(
            dir,
            &[action, "--locked"],
            "rust.native-std = true in the root package",
        );
    }
    write(
        dir,
        "alunan.toml",
        &manifest.replace("allocator = \"system\"", ""),
    );
    err(
        dir,
        &["check", "--locked"],
        "Rust alloc requires rust.allocator",
    );
    for ceiling in ["alloc", "core"] {
        write(
            dir,
            "alunan.toml",
            &manifest.replace("\"std\"", &format!("\"{ceiling}\"")),
        );
        err(dir, &["check"], "Rust unit needs std");
    }
    write(dir, "alunan.toml", &manifest);
    let source = fs::read_to_string(dir.join("src/main.alu")).unwrap();
    write(
        dir,
        "src/main.alu",
        &source.replace("Foreign<rust::words>, ", ""),
    );
    err(dir, &["check"], "requires Foreign<rust::words>");
}

#[test]
fn rust_hashmap_rechecks_native_entropy_without_changing_the_lock_or_output() {
    let tmp = rust_std_command("rust-hashmap", "counts");
    let dir = tmp.path();
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let grant = r#"native-entropy = "counts""#;
    let host = report(dir, &["--locked"]);
    assert!(
        host.contains("Rust native entropy for rust::counts"),
        "{host}"
    );
    ok(dir, &["run", "--locked"]);
    ok(dir, &["build", "--locked", "-o", "peak"]);
    let exe = fs::read(dir.join("peak")).unwrap();
    write(dir, "alunan.toml", &app.replace(grant, ""));
    for action in [
        &["check", "--locked"][..],
        &["build", "--locked", "-o", "peak"],
        &["run", "--locked"],
    ] {
        err(dir, action, "Rust std needs rust.native-entropy");
    }
    assert_eq!(fs::read(dir.join("peak")).unwrap(), exe);
    write(
        dir,
        "alunan.toml",
        &app.replace(grant, r#"native-entropy = "other""#),
    );
    err(
        dir,
        &["check", "--locked"],
        "requires a direct Rust std crate",
    );
    write(dir, "alunan.toml", &app.replace("native-std = true", ""));
    err(dir, &["check", "--locked"], "rust.native-std = true");
    assert_eq!(fs::read(dir.join("alunan.lock")).unwrap(), lock);
}

#[test]
fn rust_native_entropy_cannot_cover_core_unlisted_imports_or_a_second_crate() {
    let tmp = rust_std_command("rust-hashmap", "counts");
    let dir = tmp.path();
    let source = fs::read_to_string(dir.join("counts/src/lib.rs")).unwrap();
    write(
        dir,
        "counts/src/lib.rs",
        "#![no_std]\npub fn peak_frequency(_: &[u8]) -> u32 { 0 }",
    );
    err(
        dir,
        &["check", "--locked"],
        "requires a direct Rust std crate",
    );

    write(
        dir,
        "counts/src/lib.rs",
        &source.replace(
            "let mut counts",
            r#"
        extern "C" { fn putchar(ch: i32) -> i32; }
        unsafe { putchar(65); }
        let mut counts"#,
        ),
    );
    err(
        dir,
        &["build", "--locked"],
        "unexpected native import putchar",
    );

    write(dir, "counts/src/lib.rs", &source);
    write(dir, "other/Cargo.toml", &manifest("other"));
    write(dir, "other/src/lib.rs", "#![no_std]");
    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    write(
        dir,
        "alunan.toml",
        &format!("{app}\nother = {{ path = 'other' }}\n"),
    );
    err(dir, &["check"], "requires a single Rust dependency");
    write(dir, "alunan.toml", &app);
    let cargo = fs::read_to_string(dir.join("counts/Cargo.toml")).unwrap();
    write(
        dir,
        "counts/Cargo.toml",
        &format!("{cargo}\n[dependencies]\nother = {{ path = '../other' }}\n"),
    );
    err(dir, &["check"], "with no Cargo dependencies");
}

#[test]
fn rust_entropy_graph_requires_its_own_grant_and_a_single_root_edge() {
    let tmp = rust_std_command("rust-json-keys", "keys");
    let dir = tmp.path();
    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let grant = app
        .lines()
        .find(|line| line.starts_with("native-entropy"))
        .unwrap();
    let host = report(dir, &["--locked"]);
    assert!(
        host.contains(grant) && host.contains("hifijson 0.5.1 [alloc]"),
        "{host}"
    );
    ok(dir, &["run", "--locked"]);

    write(dir, "alunan.toml", &app.replace(grant, ""));
    err(
        dir,
        &["explain", "--host", "--locked"],
        "Rust std needs rust.native-entropy",
    );
    write(
        dir,
        "alunan.toml",
        &app.replace(grant, r#"native-entropy = "keys""#),
    );
    err(dir, &["run", "--locked"], "with no Cargo dependencies");

    write(
        dir,
        "alunan.toml",
        &app.replace("graph = \"keys\"", "graph = \"other\""),
    );
    err(
        dir,
        &["check", "--locked"],
        "must name the single Rust dependency",
    );
    write(dir, "other/Cargo.toml", &manifest("other"));
    write(dir, "other/src/lib.rs", "#![no_std]");
    write(
        dir,
        "alunan.toml",
        &format!("{app}\nother = {{ path = 'other' }}\n"),
    );
    err(dir, &["check"], "must name the single Rust dependency");
}

fn review_entropy(dir: &Path, field: &str, reason: &str) -> String {
    let output = command(dir, &["check", "--locked"]);
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{error}");
    assert!(error.contains(reason), "{error}");
    let marker = format!("{field} = \"");
    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let value = |text: &str| {
        let (_, tail) = text.split_once(&marker).unwrap();
        tail.split_once('"').unwrap().0.to_owned()
    };
    write(
        dir,
        "alunan.toml",
        &app.replace(&value(&app), &value(&error)),
    );
    error
}

#[test]
fn rust_entropy_graph_checks_local_sources_on_repeated_locked_commands() {
    let tmp = rust_std_command("rust-json-keys", "keys");
    let dir = tmp.path();
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let (start, rest) = app.split_once(", sources = ").unwrap();
    write(
        dir,
        "alunan.toml",
        &format!("{start} }}{}", rest.split_once('}').unwrap().1),
    );
    err(
        dir,
        &["check", "--locked"],
        "rust.native-entropy local inputs changed",
    );
    write(dir, "alunan.toml", &app);
    ok(dir, &["check", "--locked"]);
    write(dir, "keys/src/unused.rs", "compile_error!(\"unused\");");
    ok(dir, &["check", "--locked"]);

    let cargo = fs::read_to_string(dir.join("keys/Cargo.toml")).unwrap();
    write(dir, "keys/Cargo.toml", &cargo.replace("2021", "2018"));
    err(
        dir,
        &["check", "--locked"],
        "rust.native-entropy local inputs changed",
    );
    write(dir, "keys/Cargo.toml", &cargo);

    let lib = dir.join("keys/src/lib.rs");
    let modified = lib.metadata().unwrap().modified().unwrap();
    let source = fs::read_to_string(&lib).unwrap();
    fs::write(&lib, source.replace("duplicates += 1", "duplicates += 2")).unwrap();
    fs::File::open(&lib)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    for action in ["check", "build", "run"] {
        err(
            dir,
            &[action, "--locked"],
            "rust.native-entropy local inputs changed",
        );
    }
    assert_eq!(fs::read(dir.join("alunan.lock")).unwrap(), lock);
}

#[test]
fn rust_entropy_graph_rejects_compile_time_environment_inputs() {
    let tmp = rust_std_command("rust-json-keys", "keys");
    let dir = tmp.path();
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    let lib = "keys/src/lib.rs";
    let source = fs::read_to_string(dir.join(lib)).unwrap();
    let denied =
        |name| format!("rust.native-entropy rejects compile-time environment input {name}");
    write(
        dir,
        lib,
        &source.replace(
            "duplicates += 1",
            r#"duplicates += if option_env!("ALUNAN_TEST_PATTERN").is_some() { 2 } else { 1 }"#,
        ),
    );
    err(dir, &["check", "--locked"], &denied("ALUNAN_TEST_PATTERN"));

    write(dir, lib, &source);
    ok(dir, &["check", "--locked"]);
    write(
        dir,
        lib,
        &source.replace(
            "duplicates += 1",
            r#"use std::env as read;
            duplicates += if read!(concat!("CARGO_", "MANIFEST_DIR")).ends_with("/moved/keys") { 2 } else { 1 }"#,
        ),
    );
    err(dir, &["check", "--locked"], &denied("CARGO_MANIFEST_DIR"));
    let moved = tempfile::tempdir().unwrap();
    let new = moved.path().join("moved");
    fs::rename(dir, &new).unwrap();
    for action in ["check", "build", "run"] {
        err(&new, &[action, "--locked"], &denied("CARGO_MANIFEST_DIR"));
    }
    assert_eq!(fs::read(new.join("alunan.lock")).unwrap(), lock);
}

#[test]
fn rust_entropy_graph_tracks_transitive_modules_and_includes_across_moves() {
    use std::os::unix::fs::symlink;
    let tmp = rust_std_command("rust-json-keys", "keys");
    let dir = tmp.path();
    let cargo = fs::read_to_string(dir.join("keys/Cargo.toml")).unwrap();
    write(
        dir,
        "keys/Cargo.toml",
        &format!("{cargo}\nstep = {{ path = '../step' }}"),
    );
    let lib = fs::read_to_string(dir.join("keys/src/lib.rs")).unwrap();
    write(
        dir,
        "keys/src/lib.rs",
        &lib.replace("duplicates += 1", "duplicates += step::amount()"),
    );
    write(dir, "step/Cargo.toml", &manifest("step"));
    write(dir, "step/src/lib.rs", "mod data; pub use data::amount;");
    write(
        dir,
        "step/src/data.rs",
        r#"pub fn amount() -> u32 {
        assert_eq!(env!("CARGO_PKG_NAME"), "step");
        assert_eq!(env!("CARGO_PKG_VERSION"), "1.0.0");
        (include_bytes!("left value")[0] - include_bytes!("right value")[0]) as u32
    }"#,
    );
    write(dir, "step/src/two", "2");
    write(dir, "step/src/one", "1");
    symlink("two", dir.join("step/src/left value")).unwrap();
    symlink("one", dir.join("step/src/right value")).unwrap();

    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let grant = app
        .lines()
        .find(|line| line.starts_with("native-entropy"))
        .unwrap();
    write(dir, "alunan.toml", &app.replace(grant, ""));
    err(dir, &["check"], "Rust std needs rust.native-entropy");
    write(dir, "alunan.toml", &app);
    review_entropy(dir, "blake3", "rust.native-entropy graph changed");
    let inputs = review_entropy(dir, "sources", "rust.native-entropy local inputs changed");
    for path in ["step/Cargo.toml", "step/src/data.rs", "step/src/left value"] {
        assert!(inputs.contains(path), "{inputs}");
    }
    let moved = tempfile::tempdir().unwrap();
    let new = moved.path().join("moved checkout");
    fs::rename(dir, &new).unwrap();
    ok(&new, &["run", "--locked"]);
    let src = new.join("step/src");
    fs::rename(src.join("left value"), src.join("tmp")).unwrap();
    fs::rename(src.join("right value"), src.join("left value")).unwrap();
    fs::rename(src.join("tmp"), src.join("right value")).unwrap();
    err(
        &new,
        &["check", "--locked"],
        "rust.native-entropy local inputs changed",
    );

    write(
        &new,
        "step/Cargo.toml",
        &(manifest("step") + "description = 'synthetic=value'\n"),
    );
    write(
        &new,
        "step/src/data.rs",
        r#"pub fn amount() -> u32 { env!("CARGO_PKG_DESCRIPTION").len() as u32 }"#,
    );
    let output = command(&new, &["check", "--locked"]);
    assert_eq!(output.status.code(), Some(2));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("compile-time environment input CARGO_PKG_DESCRIPTION"),
        "{error}"
    );
    assert!(!error.contains("synthetic=value"));
}

#[test]
fn rust_entropy_graph_still_requires_std_and_rejects_unlisted_imports() {
    let tmp = rust_std_command("rust-json-keys", "keys");
    let dir = tmp.path();
    let source = fs::read_to_string(dir.join("keys/src/lib.rs")).unwrap();
    write(
        dir,
        "keys/src/lib.rs",
        &source.replace(
            "let mut seen",
            r#"
        extern "C" { fn putchar(ch: i32) -> i32; }
        unsafe { putchar(65); }
        let mut seen"#,
        ),
    );
    review_entropy(dir, "sources", "rust.native-entropy local inputs changed");
    err(
        dir,
        &["build", "--locked"],
        "unexpected native import putchar",
    );
    write(
        dir,
        "keys/src/lib.rs",
        "#![no_std]\npub fn duplicate_keys(_: &[u8]) -> Result<u32, u32> { Ok(0) }",
    );
    err(dir, &["check", "--locked"], "graph requires Rust std");
}

#[test]
fn rust_entropy_graph_rejects_stale_locks_and_changed_cargo_selections() {
    let tmp = rust_std_command("rust-json-keys", "keys");
    let dir = tmp.path();
    let lock = fs::read_to_string(dir.join("alunan.lock")).unwrap();
    let stale = lock.replace("target = \"keys\"", "target = \"other\"");
    write(dir, "alunan.lock", &stale);
    for args in [&["check"][..], &["build", "--locked"]] {
        err(
            dir,
            args,
            "requires a matching Rust selection in alunan.lock",
        );
    }
    assert_eq!(fs::read_to_string(dir.join("alunan.lock")).unwrap(), stale);
    write(dir, "alunan.lock", &lock);

    let cargo = fs::read_to_string(dir.join("keys/Cargo.toml")).unwrap();
    for changed in [
        cargo.replace(r#"["alloc"]"#, r#"["alloc", "std"]"#),
        cargo.replace("hifijson = {", r#"parser = { package = "hifijson","#),
    ] {
        write(dir, "keys/Cargo.toml", &changed);
        err(
            dir,
            &["check", "--locked"],
            "rust.native-entropy graph changed",
        );
        assert_eq!(fs::read_to_string(dir.join("alunan.lock")).unwrap(), lock);
    }

    write(dir, "other/Cargo.toml", &manifest("other"));
    write(dir, "other/src/lib.rs", "#![no_std]");
    write(
        dir,
        "keys/Cargo.toml",
        &format!("{cargo}\nother = {{ path = '../other' }}\n"),
    );
    err(
        dir,
        &["check"],
        "requires a matching Rust selection in alunan.lock",
    );
    assert_eq!(fs::read_to_string(dir.join("alunan.lock")).unwrap(), lock);

    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let grant = app
        .lines()
        .find(|line| line.starts_with("native-entropy"))
        .unwrap();
    write(dir, "alunan.toml", &app.replace(grant, ""));
    err(dir, &["check"], "Rust std needs rust.native-entropy");
    write(dir, "alunan.toml", &app);
    err(
        dir,
        &["build", "--locked"],
        "rust.native-entropy graph changed",
    );
}

#[test]
fn rust_regex_requires_std_and_pins_the_matcher_and_its_features() {
    let tmp = rust_std_command("rust-regex", "alerts");
    let dir = tmp.path();
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    let app = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let cargo = fs::read_to_string(dir.join("alerts/Cargo.toml")).unwrap();
    let source = fs::read_to_string(dir.join("alerts/src/lib.rs")).unwrap();
    let locked = &["check", "--locked"];
    ok(dir, locked);

    for (setting, reason) in [
        (
            "allocator = \"system\"",
            "Rust alloc requires rust.allocator",
        ),
        ("native-std = true", "Rust std requires rust.native-std"),
    ] {
        write(dir, "alunan.toml", &app.replace(setting, ""));
        err(dir, locked, reason);
    }
    write(dir, "alunan.toml", &app);

    write(
        dir,
        "alerts/Cargo.toml",
        &cargo.replace(r#"["std"]"#, r#"["std", "perf-backtrack"]"#),
    );
    err(dir, locked, "rust.native-entropy graph changed");
    write(dir, "alerts/Cargo.toml", &cargo);
    write(dir, "alerts/src/lib.rs", &source.replace("ERROR", "DEBUG"));
    err(dir, locked, "rust.native-entropy local inputs changed");
    assert_eq!(fs::read(dir.join("alunan.lock")).unwrap(), lock);

    // Drop the grant so the changed runtime request reaches the unit check.
    write(dir, "alerts/src/lib.rs", &source);
    let grant = app
        .lines()
        .find(|line| line.starts_with("native-entropy"))
        .unwrap();
    write(
        dir,
        "alunan.toml",
        &app.replace(grant, "").replace(", runtime = \"std\"", ""),
    );
    err(dir, &["check"], "regex-syntax 0.8.12 [std] ceiling core");
}

#[test]
fn rust_std_registry_lock_rejects_a_changed_checksum_or_runtime_request() {
    let tmp = rust_std_command("rust-json", "logs");
    let dir = tmp.path();
    let host = report(dir, &["--locked"]);
    let (_, runtime) = host.split_once("Rust std runtime").unwrap();
    let (std, _) = runtime.split_once("Rust alloc runtime").unwrap();
    assert!(
        std.contains(
            "rust.dependencies.logs -> logs 0.1.0 [] -> hifijson 0.5.1 [alloc,std] ceiling std"
        ),
        "{host}"
    );

    let lock = fs::read_to_string(dir.join("alunan.lock")).unwrap();
    let stale = lock.replace("checksum = \"5", "checksum = \"0");
    write(dir, "alunan.lock", &stale);
    err(dir, &["build", "--locked"], "checksum for `hifijson");
    assert_eq!(fs::read_to_string(dir.join("alunan.lock")).unwrap(), stale);
    write(dir, "alunan.lock", &lock);

    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    write(
        dir,
        "alunan.toml",
        &manifest.replace(", runtime = \"std\"", ""),
    );
    err(
        dir,
        &["check", "--locked"],
        "missing or stale under --locked",
    );
    assert_eq!(fs::read_to_string(dir.join("alunan.lock")).unwrap(), lock);
    err(dir, &["check"], "hifijson 0.5.1 [alloc,std] ceiling core");
}

#[test]
fn rust_std_registry_feature_change_rechecks_authority_with_the_same_lock() {
    let tmp = rust_std_command("rust-json", "logs");
    let dir = tmp.path();
    let lock = fs::read(dir.join("alunan.lock")).unwrap();
    let source = fs::read_to_string(dir.join("src/main.alu")).unwrap();
    for (change, reason) in [
        (
            source.replace("Foreign<rust::logs>, ", ""),
            "requires Foreign<rust::logs>",
        ),
        (
            source.replace("use foreign", "use reviewed"),
            "no matching admission",
        ),
    ] {
        write(dir, "src/main.alu", &change);
        err(dir, &["check", "--locked"], reason);
    }
    write(dir, "src/main.alu", &source);

    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let alloc_only = manifest.replace("native-std = true", "");
    write(dir, "alunan.toml", &alloc_only);
    err(
        dir,
        &["run", "--locked"],
        "rust.native-std = true in the root package",
    );

    let cargo = fs::read_to_string(dir.join("logs/Cargo.toml")).unwrap();
    write(dir, "logs/Cargo.toml", &cargo.replace(", \"std\"", ""));
    ok(dir, &["run", "--locked"]);
    write(
        dir,
        "alunan.toml",
        &alloc_only.replace("allocator = \"system\"", ""),
    );
    err(
        dir,
        &["check", "--locked"],
        "Rust alloc requires rust.allocator",
    );
    assert_eq!(fs::read(dir.join("alunan.lock")).unwrap(), lock);
}

#[test]
fn rust_std_preserves_abort_and_refuses_unlisted_native_imports() {
    use std::os::unix::process::ExitStatusExt;
    let tmp = checksum_command();
    let dir = tmp.path();
    let manifest = fs::read_to_string(dir.join("alunan.toml")).unwrap();
    let app = manifest
        .replace(
            "[rust.dependencies]",
            "[rust]\nallocator='system'\nnative-std=true\n[rust.dependencies]",
        )
        .replace("features =", "runtime = 'std', features =");
    write(dir, "alunan.toml", &app);
    let host = report(dir, &[]);
    assert!(
        host.contains("Rust core runtime") && !host.contains("Rust std runtime"),
        "{host}"
    );
    write(
        dir,
        "checksums/src/lib.rs",
        "pub fn digest(_: &[u8]) -> u32 { panic!(\"probe failure\") }",
    );
    let child = command(dir, &["run", "--locked"]);
    assert_eq!(child.status.signal(), Some(6), "{child:?}");
    assert!(String::from_utf8_lossy(&child.stderr).contains("probe failure"));
    write(
        dir,
        "checksums/src/lib.rs",
        r#"pub fn digest(_: &[u8]) -> u32 {
        extern "C" { fn putchar(ch: i32) -> i32; }
        unsafe { putchar(65) as u32 }
    }"#,
    );
    err(
        dir,
        &["build", "--locked"],
        "unexpected native import putchar",
    );
}

#[test]
fn rust_std_checks_each_path_to_a_shared_feature_and_keeps_review_local() {
    let tmp = checksum_command();
    let dir = tmp.path();
    let root = fs::read_to_string(dir.join("alunan.toml"))
        .unwrap()
        .replace(
            "[rust.dependencies]",
            "[rust]\nnative-std=true\nallocator='system'\n[rust.dependencies]",
        )
        + "\ncodec={path='codec', runtime='std'}\nhelper={path='helper',runtime='alloc'}\n";
    write(dir, "alunan.toml", &root);
    write(
        dir,
        "codec/Cargo.toml",
        &(manifest("codec")
            + "edition='2021'\n[dependencies]\nhelper={path='../helper',features=['tables']}"),
    );
    write(
        dir,
        "codec/src/lib.rs",
        "#![no_std]\npub fn digest(bytes: &[u8]) -> u32 { helper::digest(bytes) }",
    );
    write(
        dir,
        "helper/Cargo.toml",
        &(manifest("helper") + "edition='2021'\n[features]\ntables=[]"),
    );
    write(
        dir,
        "helper/src/lib.rs",
        r#"#![cfg_attr(not(feature="tables"), no_std)]
pub fn digest(bytes: &[u8]) -> u32 { bytes.iter().map(|&x| u32::from(x)).sum() }
"#,
    );
    write(
        dir,
        "src/main.alu",
        r#"use reviewed rust::checksums::digest;
use foreign rust::codec::digest as outside;
fn main() -> Int needs Foreign<rust::codec>, Abort, Stall {
    if outside(b"ABC") == digest(b"ABC") { 0 } else { 1 }
}"#,
    );
    let failed = command(dir, &["check"]);
    assert_eq!(failed.status.code(), Some(2));
    let message = String::from_utf8(failed.stderr).unwrap();
    for path in [
        "rust.dependencies.codec -> codec 1.0.0 [] -> helper 1.0.0 [tables] ceiling std",
        "rust.dependencies.helper -> helper 1.0.0 [tables] ceiling alloc",
    ] {
        assert!(message.contains(path), "{message}");
    }
    write(
        dir,
        "alunan.toml",
        &root.replace("runtime='alloc'", "runtime='std'"),
    );
    ok(dir, &["run"]);
    assert!(report(dir, &["--locked"]).contains("reviewed byte-sum v1"));
}
