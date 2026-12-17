use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const ISSUE_API: &str = "examples/issue-api";

fn doc(dir: &Path, path: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .args(["doc", "--locked", path])
        .output()
        .unwrap()
}

fn docs(path: &str) -> String {
    let output = doc(Path::new(ISSUE_API), path);
    assert!(
        output.status.success(),
        "{path}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn issue_api_lists_the_paths_a_caller_can_import() {
    let text = docs("issue_api");
    for name in [
        "EditRequest",
        "JsonError",
        "RequestError",
        "Route",
        "decode",
        "editJson",
        "issueJson",
    ] {
        assert!(text.contains(&format!("issue_api::{name}")), "{text}");
    }
    for private in [
        "issue_api::routes",
        "issue_api::json",
        "fn version(",
        "zzAlu",
    ] {
        assert!(!text.contains(private), "{text}");
    }
}

#[test]
fn re_exports_show_the_signature_and_types_without_the_function_body() {
    let text = docs("issue_api::decode");
    for part in [
        "issue_api::decode",
        "method: Bytes",
        "path: Bytes",
        "ifMatch: Bytes",
        "issueOpen: Bytes",
        "title: Bytes",
        "Result<Route, RequestError>",
    ] {
        assert!(text.contains(part), "{text}");
    }
    assert!(!text.contains("issue_api::issueJson"), "{text}");
    assert!(!text.contains("b\"POST\""), "{text}");

    let route = docs("issue_api::Route");
    assert!(
        route.contains("issue_api::Route") && route.contains("enum"),
        "{route}"
    );
    let request = docs("issue_api::EditRequest");
    assert!(
        request.contains("issue_api::EditRequest") && request.contains("struct"),
        "{request}"
    );
}

#[test]
fn private_and_unknown_paths_fail_without_partial_docs() {
    for path in [
        "issue_api::routes",
        "issue_api::routes::decode",
        "issue_api::version",
        "issue_api::missing",
    ] {
        let out = doc(Path::new(ISSUE_API), path);
        assert!(!out.status.success(), "{path}");
        assert!(out.stdout.is_empty(), "{path}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains(path), "{error}");
    }
}

#[test]
fn locked_docs_reject_stale_and_malformed_locks_without_rewriting_them() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/lib.alu"), "pub fn ready() -> Bool { true }").unwrap();
    fs::write(
        dir.join("alunan.toml"),
        "[package]\nname='api'\nversion='1.0.0'",
    )
    .unwrap();
    let lock = dir.join("alunan.lock");
    for content in ["version = 1\npackage = []\n", "version = ["] {
        fs::write(&lock, content).unwrap();
        let out = doc(dir, "api::ready");
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("alunan.lock"), "{error}");
        assert_eq!(fs::read_to_string(&lock).unwrap(), content);
    }
}

#[test]
fn unused_library_re_exports_keep_their_public_aliases() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(
        dir.join("alunan.toml"),
        "[package]\nname='my-api'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/lib.alu"),
        "pub use std::fs::{readInto as read, ReadFile};",
    )
    .unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_alunan"))
            .current_dir(dir)
            .arg("check")
            .status()
            .unwrap()
            .success()
    );
    let out = doc(dir, "my_api");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let api = String::from_utf8(out.stdout).unwrap();
    assert!(api.contains("my_api::ReadFile\tbuiltin"));
    assert!(api.contains("my_api::read\tpub fn readInto<S>"));
    assert!(api.contains("needs FsRead<S>"));
    assert!(!api.contains("my_api::readInto"));

    fs::write(dir.join("src/lib.alu"), "pub use std::fs::*;").unwrap();
    let out = doc(dir, "my_api");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("my_api::readInto\tpub fn readInto"));
    let out = doc(dir, "my_api::walk::walkTree");
    assert!(out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("my_api::walk::walkTree\tpub fn walkTree")
    );
}
