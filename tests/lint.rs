use std::{fs, path::Path, process::Command};

const HEADER: &str = "fn log() -> Unit {}
fn main(argv: &[Bytes]) -> Int {
    let n = argv.len();
    let mut end = 0;
    end = n;
    let mut head = [0u8; 2];
    head[0] = 129u8;
    head[1] = 2u8;
    log();
    if end != n { return 1; }
    if head[1] != 2u8 { return 3; }
    0
}
";

fn invoke(dir: &Path, args: &[&str], code: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env_remove("ALUNAN_LINT_TRUST")
        .args(args)
        .output()
        .unwrap();
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?} {err}");
    assert!(out.stdout.is_empty());
    err
}

fn lint(source: &str) -> String {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("header.alu"), source).unwrap();
    invoke(temp.path(), &["lint", "header.alu"], 0)
}

#[test]
fn header_mutations_warn_independently_even_when_both_bugs_pass() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let assign = HEADER.replace("end = n;", "end = end;");
    let compare = HEADER.replace("end != n", "end != end");
    let both = assign.replace("end != n", "end != end");
    let byte = HEADER.replace("head[1] =", "head[0] =");
    let discard = HEADER.replace("log();", "discard log();");
    for (source, status, expected) in [
        (HEADER, 0, vec![]),
        (&assign, 1, vec!["self_assignment"]),
        (&compare, 0, vec!["self_comparison"]),
        (&both, 0, vec!["self_assignment", "self_comparison"]),
        (&byte, 3, vec!["overwritten_byte"]),
        (&discard, 0, vec!["redundant_discard"]),
    ] {
        fs::write(dir.join("header.alu"), source).unwrap();
        assert_eq!(invoke(dir, &["check", "header.alu"], 0), "");
        assert_eq!(
            invoke(dir, &["run", "header.alu", "--", "example"], status),
            ""
        );
        let report = invoke(dir, &["lint", "header.alu"], 0);
        let ids = report
            .lines()
            .filter_map(|line| {
                line.strip_prefix("warning[alunan/")?
                    .split_once(']')
                    .map(|p| p.0)
            })
            .collect::<Vec<_>>();
        assert_eq!(ids, expected, "{report}");
        assert_eq!(fs::read_to_string(dir.join("header.alu")).unwrap(), source);
    }
    let report = lint(&both);
    assert!(
        report.contains("header.alu:5:11")
            && report.contains("---   ^^^")
            && report.contains("`end` keeps its old value"),
        "{report}"
    );
    assert!(
        report.contains("header.alu:10:15")
            && report.contains("---    ^^^")
            && report.contains("`end != end` is always false"),
        "{report}"
    );
    assert!(!report.contains("suggestion"));
    let report = lint(&byte);
    assert!(
        report.contains("header.alu:8:5")
            && report.contains("------- previous write")
            && report.contains("^^^^^^^"),
        "{report}"
    );
    assert!(!report.contains("suggestion"));
}

#[test]
fn only_adjacent_literal_writes_to_one_slot_count() {
    for stores in [
        "head[0] = 1u8; head[0] = head[0];",
        "if n == 0 { head[0] = 1u8; } else { head[0] = 2u8; }",
        "head[0] = 1u8; log(); head[0] = 2u8;",
        "let i = 0; head[i] = 1u8; head[i] = 2u8;",
        "let mut other = [0u8; 2]; head[0] = 1u8; other[0] = 2u8;",
    ] {
        assert_eq!(lint(&HEADER.replace("head[0] = 129u8;", stores)), "");
    }
    let three = HEADER.replace(
        "head[0] = 129u8;",
        "head[0] = 1u8; // comment\n    head[0] = 2u8;\n    head[0] = 3u8;",
    );
    let report = lint(&three);
    assert_eq!(
        report.matches("alunan/overwritten_byte").count(),
        2,
        "{report}"
    );
    assert!(report.contains("header.alu:8:5") && report.contains("header.alu:9:5"));
}

#[test]
fn only_bare_scalar_bindings_count() {
    assert_eq!(
        lint(
            "fn f() -> usize { 0 }
fn write(a: &mut [u8]) -> Unit { if a.len() > 0 { a[0] = 1u8; a[0] = 2u8; } }
fn test(x: Float) -> Bool {
    let mut n = 0;
    n += n;
    n = (n);
    let m = n;
    let a = [0u8; 1];
    n == m || (n) == n || x != x || f() == f() || a[0] == a[0]
}"
        ),
        ""
    );
    for (operator, value) in [
        ("==", true),
        ("!=", false),
        ("<", false),
        (">", false),
        ("<=", true),
        (">=", true),
    ] {
        let report = lint(&format!("fn test(n: i64) -> Bool {{ n {operator} n }}"));
        assert!(report.contains(&format!("always {value}")), "{report}");
    }
    let report = lint("fn test() -> Bool { let mut b = true; b = b; b != b }");
    assert!(report.contains("alunan/self_assignment") && report.contains("alunan/self_comparison"));
}

#[test]
fn discard_suggestion_preserves_the_call_and_comments() {
    let source = "effect Count { fn tick() -> Unit; }
handler Counter(n: &mut usize) implements Count {
    fn tick() -> Unit { if n < 2 { n += 1; } }
}
fn log() -> Unit needs Count { Count.tick(); }
fn test() -> Unit needs Count { discard log(); }
fn main() -> Int {
    let mut n = 0;
    handle test() with Counter(&mut n);
    if n == 1 { return 0; }
    1
}";
    let report = lint(source);
    assert!(report.contains("suggestion: `log();`"), "{report}");
    let commented = lint(&source.replace("discard log", "discard // keep\n log"));
    assert!(commented.contains("alunan/redundant_discard") && !commented.contains("suggestion"));
    let temp = tempfile::tempdir().unwrap();
    for program in [
        source.to_owned(),
        source.replace("discard log();", "log();"),
    ] {
        fs::write(temp.path().join("count.alu"), program).unwrap();
        invoke(temp.path(), &["run", "count.alu"], 0);
    }
    assert_eq!(lint(include_str!("programs/explicit-discard.alu")), "");
}

#[test]
fn mandatory_failures_precede_warnings() {
    for (source, reason) in [
        (
            r#"fn main() -> Unit needs Stdout { let mut n = 0; n = n; discard Stdout.line(b"x"); }"#.to_owned(),
            "Stdout requires an explicit use",
        ),
        (
            HEADER
                .replace("head[1] =", "head[2] =")
                .replace("end = n;", "end = end;"),
            "cannot prove the byte index",
        ),
        (
            include_str!("programs/explicit-discard.alu")
                .replace("needs Writer", "")
                .replace(
                    "let mut stopped = 0;",
                    "let mut stopped = 0; stopped = stopped;",
                ),
            "Writer.send requires Writer",
        ),
        (
            include_str!("programs/explicit-discard.alu").replace(
                "discard Writer.send(b\"first\");",
                "Writer.send(b\"first\");",
            ),
            "unused",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("header.alu"), source).unwrap();
        let err = invoke(temp.path(), &["check", "header.alu"], 2);
        assert!(err.contains(reason) && !err.contains("warning["), "{err}");
        for action in ["build", "run", "lint"] {
            assert_eq!(invoke(temp.path(), &[action, "header.alu"], 2), err);
        }
    }
}

#[test]
fn target_width_is_checked_before_linting() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("width.alu"),
        "fn f() -> Bool { let n = 4294967296; n == n }",
    )
    .unwrap();
    let args = |verb| [verb, "--target", "wasm32-wasip2", "width.alu"];
    let err = invoke(dir, &args("check"), 2);
    assert!(err.contains("does not fit usize"));
    assert_eq!(invoke(dir, &args("lint"), 2), err);
    let native = invoke(
        dir,
        &["lint", "--target", "aarch64-apple-darwin", "width.alu"],
        0,
    );
    assert!(native.contains("alunan/self_comparison"));
}

fn package() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(
        dir.join("alunan.toml"),
        "[package]\nname='app'\nversion='1.0.0'\n",
    )
    .unwrap();
    temp
}

#[test]
fn selected_crates_report_original_module_locations_in_file_order() {
    let temp = package();
    let dir = temp.path();
    fs::write(
        dir.join("src/lib.alu"),
        "pub fn same(b: Bool) -> Bool { b == b }",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.alu"),
        "mod zed; mod alpha; fn main() -> Unit {}",
    )
    .unwrap();
    let unused = "// café\nfn unused(x: u8) -> Bool { x == x }";
    for module in ["zed", "alpha"] {
        fs::write(dir.join(format!("src/{module}.alu")), unused).unwrap();
    }
    invoke(dir, &["check"], 0);
    let args = ["lint", "--locked", "--bin", "app"];
    let report = invoke(dir, &args, 0);
    assert_eq!(
        report.matches("alunan/self_comparison").count(),
        2,
        "{report}"
    );
    assert!(
        report.contains("src/alpha.alu:2:33") && report.contains(unused.lines().nth(1).unwrap()),
        "{report}"
    );
    assert!(!report.contains("lib.alu"));
    assert_eq!(report, invoke(dir, &args, 0));
    let all = invoke(dir, &["lint", "--workspace", "--locked"], 0);
    let files: Vec<_> = all
        .lines()
        .filter_map(|line| {
            line.split_once("src/")
                .map(|(_, rest)| rest.split(':').next().unwrap())
        })
        .collect();
    assert_eq!(files, ["alpha.alu", "lib.alu", "zed.alu"], "{all}");
    assert!(!dir.join("target").exists());
}

fn policy(dir: &Path, levels: &str) {
    fs::create_dir_all(dir.join("lints")).unwrap();
    fs::write(
        dir.join("lints/policy.toml"),
        format!("version = 1\n[levels]\n{levels}\n"),
    )
    .unwrap();
}

#[test]
fn only_project_lint_applies_levels_and_denials() {
    let temp = package();
    let dir = temp.path();
    let source = HEADER
        .replace("end = n;", "end = end;")
        .replace("end != n", "end != end")
        .replace("log();", "discard log();");
    fs::write(dir.join("src/main.alu"), &source).unwrap();
    policy(
        dir,
        "'alunan/self_assignment' = 'deny'\n'alunan/self_comparison' = 'off'",
    );
    assert_eq!(invoke(dir, &["check"], 0), "");
    let err = invoke(dir, &["lint", "-p", "app", "--locked"], 1);
    assert!(
        err.contains("deny[alunan/self_assignment]")
            && err.contains("src/main.alu:5:11")
            && err.contains("warning[alunan/redundant_discard]")
            && !err.contains("self_comparison"),
        "{err}"
    );
    assert!(!dir.join("target").exists());
    let standalone = invoke(dir, &["lint", "src/main.alu"], 0);
    assert!(
        standalone.contains("warning[alunan/self_assignment]")
            && standalone.contains("warning[alunan/self_comparison]")
    );
    assert!(invoke(dir, &["build", "--locked"], 0).starts_with("built "));
    assert_eq!(invoke(dir, &["run", "--locked", "--", "example"], 0), "");
    assert_eq!(
        fs::read_to_string(dir.join("src/main.alu")).unwrap(),
        source
    );
}

#[test]
fn discarded_result_checks_the_type_after_propagation() {
    let temp = package();
    let dir = temp.path();
    let writer = include_str!("programs/explicit-discard.alu");
    fs::write(dir.join("src/main.alu"), writer).unwrap();
    assert_eq!(invoke(dir, &["lint"], 0), "");
    policy(dir, "'alunan/discarded_result' = 'warn'");
    let err = invoke(dir, &["lint", "--locked"], 0);
    assert_eq!(
        err.matches("warning[alunan/discarded_result]").count(),
        1,
        "{err}"
    );
    assert!(
        err.contains("discard Writer.send(b\"first\");") && !err.contains("suggestion"),
        "{err}"
    );
}

#[test]
fn invalid_policy_fails_before_printing_any_findings() {
    let temp = package();
    let dir = temp.path();
    let source = HEADER.replace("end = n;", "end = end;");
    fs::write(dir.join("src/main.alu"), &source).unwrap();
    fs::create_dir(dir.join("lints")).unwrap();
    for config in [
        "[levels]",
        "version=2",
        "version='1'",
        "version=1\nother=true",
        "version=1\n[levels]\n'alunan/*'='deny'",
        "version=1\n[levels]\n'alunan/unused'='off'",
        "version=1\n[levels]\n'alunan/self_assignment'='allow'",
        "version=1\n[levels]\n'alunan/self_assignment'={deny={}}",
        "version=1\n[levels]\n'alunan/self_assignment'='off'\n'alunan/self_assignment'='warn'",
        "version=1\n[levels]\n'project/custom'='warn'",
        "version=1\n[rules.'project/custom']\nabi=1",
    ] {
        fs::write(dir.join("lints/policy.toml"), config).unwrap();
        let err = invoke(dir, &["lint"], 2);
        assert!(
            err.contains("lints/policy.toml") && !err.contains("warning["),
            "{err}"
        );
    }
    assert!(invoke(dir, &["lint"], 2).contains("project rules are not supported"));
    assert!(invoke(dir, &["lint", "inspect"], 2).contains("not supported"));
    let trusted = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .env("ALUNAN_LINT_TRUST", "test")
        .arg("lint")
        .output()
        .unwrap();
    assert_eq!(trusted.status.code(), Some(2));
    assert!(
        String::from_utf8(trusted.stderr)
            .unwrap()
            .contains("ALUNAN_LINT_TRUST")
    );
    fs::write(
        dir.join("src/main.alu"),
        source.replace("head[1] =", "head[2] ="),
    )
    .unwrap();
    let check = invoke(dir, &["check"], 2);
    assert!(check.contains("cannot prove the byte index"));
    assert_eq!(invoke(dir, &["lint"], 2), check);
}

#[test]
fn policy_is_a_bounded_regular_file_and_cannot_be_a_build_output() {
    use std::os::unix::fs::symlink;
    let temp = package();
    let dir = temp.path();
    fs::write(dir.join("src/main.alu"), HEADER).unwrap();
    policy(dir, "");
    let path = dir.join("lints/policy.toml");
    fs::hard_link(&path, dir.join("alias")).unwrap();
    for dest in ["alias", "lints/policy.toml", "lints/app"] {
        assert!(invoke(dir, &["build", "-o", dest], 2).contains("package input"));
    }
    fs::write(&path, format!("version=1\n#{}", "x".repeat(256 * 1024))).unwrap();
    assert!(invoke(dir, &["lint"], 2).contains("256 KiB"));
    fs::remove_file(&path).unwrap();
    fs::write(dir.join("alias"), "version=1").unwrap();
    symlink("../alias", &path).unwrap();
    assert!(invoke(dir, &["lint"], 2).contains("lints/policy.toml"));
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(invoke(dir, &["lint"], 2).contains("regular file"));
    fs::rename(dir.join("lints"), dir.join("outside")).unwrap();
    symlink("outside", dir.join("lints")).unwrap();
    fs::remove_dir(dir.join("outside/policy.toml")).unwrap();
    assert!(invoke(dir, &["lint"], 2).contains("lints/policy.toml"));
}

#[test]
fn expectations_consume_one_finding_on_the_next_statement_even_at_deny() {
    let temp = package();
    let dir = temp.path();
    policy(
        dir,
        "'alunan/self_comparison'='deny'\n'alunan/self_assignment'='deny'",
    );
    let source = HEADER
        .replace("end = n;", "// lint-expect alunan/self_assignment because this tests the binding\n    end = end; end = end;")
        .replace("if end != n", "// lint-expect alunan/self_comparison because this tests the false branch\n    if end !=\n        end");
    let path = dir.join("src/main.alu");
    fs::write(&path, &source).unwrap();
    let err = invoke(dir, &["lint"], 1);
    assert_eq!(err.matches("deny[").count(), 1, "{err}");
    assert!(
        err.contains("src/main.alu:6:22") && err.contains("deny[alunan/self_assignment]"),
        "{err}"
    );
    let expected = source.replace("end = end; end = end;", "end = end;");
    fs::write(&path, &expected).unwrap();
    assert_eq!(invoke(dir, &["lint", "--locked"], 0), "");
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    assert_eq!(invoke(dir, &["lint", "src/main.alu"], 0), "");
}

#[test]
fn stale_invalid_and_ambiguous_expectations_fail_the_entire_batch() {
    let temp = package();
    let dir = temp.path();
    let source = HEADER.replace("log();", "discard log();");
    for (directive, statement, reason) in [
        ("alunan/self_assignment because test", "end = n;", "unused"),
        (
            "alunan/self_assignment because test",
            "\nend = end;",
            "unused",
        ),
        (
            "alunan/self_assignment because test",
            "if n == 1 { end = end; }",
            "unused",
        ),
        (
            "alunan/self_assignment because test",
            "log(); end = end;",
            "unused",
        ),
        (
            "alunan/self_comparison because test",
            "if n == n || n != n { return 1; }",
            "ambiguous",
        ),
        (
            "alunan/self_comparison because test",
            "end = end;",
            "unused",
        ),
        ("alunan/self_assignment", "end = end;", "because"),
        ("alunan/self_assignment because   ", "end = end;", "because"),
        (
            "alunan/self_assignment alunan/self_comparison because test",
            "end = end;",
            "because",
        ),
        ("alunan/typo because test", "end = end;", "unknown"),
        ("alunan/* because test", "end = end;", "unknown"),
        ("team/lost_diagnostic because test", "end = end;", "unknown"),
    ] {
        let program = source.replace(
            "end = n;",
            &format!("// lint-expect {directive}\n    {statement}"),
        );
        fs::write(dir.join("src/main.alu"), program).unwrap();
        let err = invoke(dir, &["lint"], 2);
        assert!(
            err.contains("src/main.alu:5:")
                && err.contains("lint-expect")
                && err.contains(reason)
                && !err.contains("warning["),
            "{err}"
        );
        assert_eq!(invoke(dir, &["check", "--locked"], 0), "");
    }
}

#[test]
fn standalone_skips_project_ids_and_disabled_rules_but_checks_builtin_ids() {
    let source = HEADER
        .replace(
            "end = n;",
            "// lint-expect team/lost_diagnostic because the caller handles it\n    end = n;",
        )
        .replace(
            "log();",
            "// lint-expect alunan/discarded_result because the caller handles it\n    log();",
        )
        .replace(
            "let mut end = 0;",
            "let mut end = 0; // lint-expect invalid",
        );
    assert_eq!(lint(&source), "");
    let temp = tempfile::tempdir().unwrap();
    for invalid in ["alunan/missing", "team/*", "team/rule/more"] {
        fs::write(
            temp.path().join("header.alu"),
            source.replace("team/lost_diagnostic", invalid),
        )
        .unwrap();
        assert!(invoke(temp.path(), &["lint", "header.alu"], 2).contains("unknown"));
    }
}

#[test]
fn workspace_policy_applies_once_per_original_file_across_selected_roots() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let app = dir.join("app");
    fs::create_dir_all(app.join("src")).unwrap();
    fs::write(dir.join("alunan.toml"), "[workspace]\nmembers=['app']").unwrap();
    fs::write(
        app.join("alunan.toml"),
        "[package]\nname='app'\nversion='1.0.0'",
    )
    .unwrap();
    policy(dir, "'alunan/self_comparison'='deny'");
    policy(&app, "'alunan/missing'='deny'");
    fs::write(app.join("src/main.alu"), "mod shared; fn main() -> Unit {}").unwrap();
    fs::write(app.join("src/lib.alu"), "mod shared;").unwrap();
    let shared = "mod inner {\n    fn same(n: usize) -> Bool {\n        // lint-expect alunan/self_comparison because this is the control case\n        n == n\n    }\n}\n";
    fs::write(app.join("src/shared.alu"), shared).unwrap();
    assert_eq!(invoke(&app, &["lint", "--workspace"], 0), "");
    fs::write(
        app.join("src/shared.alu"),
        shared.replace("lint-expect", "previously expected"),
    )
    .unwrap();
    let err = invoke(dir, &["lint", "--workspace", "--locked"], 1);
    assert_eq!(
        err.matches("deny[alunan/self_comparison]").count(),
        1,
        "{err}"
    );
    assert!(err.contains("app/src/shared.alu:4:14"), "{err}");
}
