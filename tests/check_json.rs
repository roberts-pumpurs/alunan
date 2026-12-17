use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[derive(Deserialize)]
struct Report {
    version: u32,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Deserialize)]
struct Diagnostic {
    #[serde(flatten)]
    primary: Location,
    related: Vec<Location>,
}

#[derive(Debug, Deserialize)]
struct Location {
    path: PathBuf,
    start: usize,
    end: usize,
    message: String,
}

impl Location {
    fn assert_range(&self, dir: &Path, path: &Path, expected: &str) {
        assert_eq!(self.path, path);
        let source = fs::read_to_string(dir.join(&self.path)).unwrap();
        assert_eq!(&source[self.start..self.end], expected);
    }
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env("HOME", dir)
        .env_remove("ALUNAN_DIR_READ_SearchRoot")
        .args(args)
        .output()
        .unwrap()
}

fn check(dir: &Path, args: &[&str], status: i32) -> Vec<Diagnostic> {
    let output = run(dir, &[&["check", "--json"][..], args].concat());
    assert_eq!(
        output.status.code(),
        Some(status),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.version, 1);
    assert_eq!(report.diagnostics.is_empty(), status == 0);
    report.diagnostics
}

#[test]
fn saved_module_ranges_follow_utf8_and_crlf_edits_and_clear_on_repair() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("main.alu"),
        "mod numbers;\nfn read() -> Int { numbers::value() }\n",
    )
    .unwrap();
    let path = Path::new("numbers.alu");
    let source = "pub fn value() -> Int {\r\n    let text = \"é\"; badToken\r\n}\r\n";
    let clean = source.replace("badToken", "42");
    fs::write(dir.join(path), &clean).unwrap();
    check(dir, &["main.alu"], 0);
    for prefix in ["", "// shifted\r\n"] {
        fs::write(dir.join(path), format!("{prefix}{source}")).unwrap();
        let errors = check(dir, &["main.alu"], 1);
        assert_eq!(errors.len(), 1);
        errors[0].primary.assert_range(dir, path, "badToken");
        assert_eq!(errors[0].primary.message, "unknown variable `badToken`");
        assert!(errors[0].related.is_empty());
    }
    fs::write(dir.join(path), clean).unwrap();
    check(dir, &["main.alu"], 0);
}

#[test]
fn call_and_related_declaration_use_their_own_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("main.alu"),
        "mod reader;\r\nfn forward(n: usize) -> Unit needs Panic { reader::validate(n); }\r\n",
    )
    .unwrap();
    fs::write(
        dir.join("reader.alu"),
        "// café\r\npub fn validate(n: usize) -> Unit needs Panic { \
         if n == 0 { panic(PanicInfo(1)); } }\r\n",
    )
    .unwrap();
    let errors = check(dir, &["main.alu"], 1);
    assert_eq!(errors.len(), 1);
    let error = &errors[0];
    error
        .primary
        .assert_range(dir, Path::new("main.alu"), "reader::validate(n)");
    assert!(error.primary.message.starts_with("validate can panic"));
    assert_eq!(error.related.len(), 1);
    error.related[0].assert_range(
        dir,
        Path::new("reader.alu"),
        "fn validate(n: usize) -> Unit needs Panic",
    );
    assert_eq!(error.related[0].message, "Panic declared here");
}

#[test]
fn independent_errors_stay_in_source_order_across_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = Path::new("order.alu");
    fs::write(
        dir.join(path),
        "fn z() -> Int { zebra }\nfn a() -> Int { apple }\n",
    )
    .unwrap();
    for _ in 0..2 {
        let errors = check(dir, &["order.alu"], 1);
        assert_eq!(errors.len(), 2);
        errors[0].primary.assert_range(dir, path, "zebra");
        errors[1].primary.assert_range(dir, path, "apple");
    }
}

#[test]
fn missing_stdout_is_a_source_error_and_plain_check_keeps_its_text_and_status() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = Path::new("grant.alu");
    let source =
        "use std::io::*;\nfn main() -> Unit needs Stall { discard Stdout.line(b\"hello\"); }\n";
    fs::write(dir.join(path), source).unwrap();
    let plain = run(dir, &["check", "grant.alu"]);
    assert_eq!(plain.status.code(), Some(2));
    assert!(plain.stdout.is_empty());
    let text = String::from_utf8(plain.stderr).unwrap();
    assert!(text.contains("error: Stdout.line requires Stdout"));
    assert!(text.contains("grant.alu:2:41"));

    let errors = check(dir, &["grant.alu"], 1);
    assert_eq!(errors.len(), 1);
    errors[0]
        .primary
        .assert_range(dir, path, "Stdout.line(b\"hello\")");
    assert_eq!(errors[0].primary.message, "Stdout.line requires Stdout");

    fs::write(
        dir.join(path),
        source.replace("needs Stall", "needs Stdout, Stall"),
    )
    .unwrap();
    let plain = run(dir, &["check", "grant.alu"]);
    assert!(plain.status.success());
    assert!(plain.stdout.is_empty() && plain.stderr.is_empty());
}

#[test]
fn invalid_options_and_missing_files_fail_without_a_report() {
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        &["check", "--json", "--json", "main.alu"][..],
        &["check", "--json", "--suspension-sites", "main.alu"],
        &["lint", "--json"],
        &["test", "--json"],
    ] {
        let output = run(tmp.path(), args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(output.stderr.starts_with(b"usage:"), "{args:?}");
    }
    let missing = run(tmp.path(), &["check", "--json", "absent.alu"]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("absent.alu"));
}

#[test]
fn locked_search_reports_the_saved_token_and_clears_it_without_runtime_grants() {
    fn copy_sources(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_sources(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }

    let tmp = tempfile::tempdir().unwrap();
    for name in ["search", "search-filters", "file-reader"] {
        let from = Path::new("examples").join(name);
        let to = tmp.path().join(name);
        copy_sources(&from.join("src"), &to.join("src"));
        for file in ["alunan.toml", "alunan.lock"] {
            fs::copy(from.join(file), to.join(file)).unwrap();
        }
    }
    let dir = tmp.path().join("search");
    let args = ["--locked", "--bin", "search"];
    let path = dir.join("src/main.alu").canonicalize().unwrap();
    let source = fs::read_to_string(&path).unwrap();
    let broken = source.replace("let i = args.index;", "let i = badToken;");
    fs::write(&path, broken).unwrap();
    let errors = check(&dir, &args, 1);
    assert_eq!(errors.len(), 1);
    errors[0].primary.assert_range(&dir, &path, "badToken");
    fs::write(&path, source).unwrap();
    check(&dir, &args, 0);
}

#[test]
fn syntax_and_resolution_failures_retain_the_original_token_or_insertion_point() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = Path::new("main.alu");
    for (source, token) in [
        ("// λ\nfn f() -> Bool { ☃ }", "☃"),
        ("// λ\nmod child { fn f() -> Bool { ☃ } }", "☃"),
        ("// λ\nmod child { fn f() -> Bool { let x = ; true } }", ";"),
        (
            "// λ\nmod child { pub(bad) fn f() -> Bool { true } }",
            "bad",
        ),
        ("mod child {}\nuse child::", ""),
        ("mod child {}\nuse child::missing;", "missing"),
        (
            "mod child {}\nfn f() -> Bool { child::unknown() }",
            "unknown",
        ),
        ("fn f<A>(a: &mut Allocator<A>) -> Unit {}", "Allocator"),
    ] {
        fs::write(dir.join(path), source).unwrap();
        let errors = check(dir, &["main.alu"], 1);
        assert_eq!(errors.len(), 1, "{source}");
        let primary = &errors[0].primary;
        primary.assert_range(dir, path, token);
        assert_eq!(primary.start, source.rfind(token).unwrap(), "{source}");
    }
}

#[test]
fn inline_alias_cycle_retains_both_related_paths_in_order() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let main = Path::new("main.alu");
    let child = Path::new("child.alu");
    fs::write(
        dir.join(main),
        "pub mod child; pub type First = child::Second;",
    )
    .unwrap();
    fs::write(
        dir.join(child),
        "// λ\npub type Second = inner::Third;\npub mod inner { pub type Third = crate::First; }",
    )
    .unwrap();
    let errors = check(dir, &["main.alu"], 1);
    assert_eq!(errors.len(), 1);
    let error = &errors[0];
    error.primary.assert_range(dir, child, "crate::First");
    assert_eq!(error.primary.message, "cyclic type alias through First");
    assert_eq!(error.related.len(), 2);
    error.related[0].assert_range(dir, main, "child::Second");
    error.related[1].assert_range(dir, child, "inner::Third");
    assert_eq!(error.related[0].message, "First depends on Second");
    assert_eq!(error.related[1].message, "Second depends on Third");
}

#[test]
fn missing_entry_points_to_eof_and_adding_main_still_requires_the_proof_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("alunan.toml"),
        "[package]\nname='app'\nversion='1.0.0'\n",
    )
    .unwrap();
    fs::create_dir(dir.join("src")).unwrap();
    let path = dir.join("src/main.alu");
    let source = "fn value() -> Int { 42 }\n";
    fs::write(&path, source).unwrap();
    let errors = check(dir, &[], 1);
    errors[0]
        .primary
        .assert_range(dir, &path.canonicalize().unwrap(), "");
    assert_eq!(errors[0].primary.start, source.len());

    fs::write(&path, format!("{source}fn main() -> Int {{ value() }}")).unwrap();
    fs::write(
        dir.join("alunan.toml"),
        "[package]\nname='app'\nversion='1.0.0'\n\
        [verify.answer]\nkind='lean'\nroot='app::value'\nproject='verify'\n\
        spec='Spec.answer'\nproof='Proof.answer'",
    )
    .unwrap();
    let output = run(dir, &["check", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("verification lock"));
}
