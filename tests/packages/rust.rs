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
