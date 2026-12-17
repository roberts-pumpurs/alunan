use std::{fs, path::Path, process::Command};

fn export(file: &Path, item: &str) -> Result<String, String> {
    let output = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .arg("dump-lean")
        .arg(file)
        .args(["--item", item])
        .output()
        .unwrap();
    if output.status.success() {
        Ok(String::from_utf8(output.stdout).unwrap())
    } else {
        assert!(output.stdout.is_empty());
        Err(String::from_utf8(output.stderr).unwrap())
    }
}

#[test]
fn rejects_an_unsupported_arm_and_checks_the_whole_root_before_export() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("branch.alu");
    fs::write(
        &file,
        "fn choose(x: u8) -> Bool {
    if x == 0u8 { return true; }
    bitAnd(x, 1u8) == 1u8
}",
    )
    .unwrap();
    let diagnostic = export(&file, "choose").unwrap_err();
    assert!(
        diagnostic.contains("bit operations") && diagnostic.contains("branch.alu:3:5"),
        "{diagnostic}"
    );
    fs::write(
        &file,
        "fn choose() -> Bool { true }
fn other() -> Bool { unknown() }",
    )
    .unwrap();
    assert!(export(&file, "choose").unwrap_err().contains("unknown"));
}

#[test]
fn source_offsets_and_graph_identity_change_independently() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("yes.alu");
    let keys = |text| {
        fs::write(&file, text).unwrap();
        let data = export(&file, "yes.alu::yes").unwrap();
        let key = |prefix| {
            data.lines()
                .find(|line| line.starts_with(prefix))
                .unwrap()
                .to_owned()
        };
        (key("-- graph "), key("-- source map "))
    };
    let original = keys("fn yes() -> Bool { true }");
    let moved = keys("// Δ\nfn yes() -> Bool { true }");
    assert_eq!(original.0, moved.0);
    assert_ne!(original.1, moved.1);
    let changed = keys("fn yes() -> Bool { false }");
    assert_ne!(original.0, changed.0);
    assert!(export(&file, "no.alu::yes").is_err());
}

#[test]
fn assumptions_are_explicit_and_must_match_an_unbound_request_or_pure_call() {
    let line = Path::new("examples/line.alu");
    let missing = export(line, "report").unwrap_err();
    assert!(missing.contains("--assume Output.line") && missing.contains("Output.line(line)?"));
    for (item, names, expected) in [
        ("report", &["Output.line", "Output.line"][..], "repeated"),
        ("report", &["Output.line", "unknown"][..], "unused"),
        ("visit", &["Output.line"][..], "handler"),
        ("visit", &["report"][..], "effectful callee"),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alunan"));
        cmd.args(["dump-lean", "--item", item]).arg(line);
        for name in names {
            cmd.args(["--assume", name]);
        }
        let result = cmd.output().unwrap();
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(!result.status.success() && result.stdout.is_empty());
        assert!(stderr.contains(expected), "{stderr}");
    }
}

#[test]
fn graph_identity_follows_reachable_helpers_and_ignores_function_indices() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("calls.alu");
    let key = |definitions: &str| {
        fs::write(
            &file,
            format!("fn root() -> Bool {{ helper() }}\n{definitions}"),
        )
        .unwrap();
        export(&file, "root")
            .unwrap()
            .lines()
            .find(|line| line.starts_with("-- graph "))
            .unwrap()
            .to_owned()
    };
    let original = key("fn helper() -> Bool { true }");
    assert_eq!(
        original,
        key("fn unrelated() -> Bool { false } fn helper() -> Bool { true }")
    );
    assert_ne!(original, key("fn helper() -> Bool { false }"));
}

#[test]
fn handler_sites_distinguish_repeated_requests_and_shared_source() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("twice.alu");
    let (reporter, _) = include_str!("../examples/line.alu")
        .split_once("fn main<")
        .unwrap();
    let call = "Output.line(line)";
    let source = reporter.replace(call, &format!("{call}?; {call}"))
        + include_str!("../verification/handlers.alu.in");
    fs::write(&file, &source).unwrap();
    let data = export(&file, "installed").unwrap();
    let sites = |function| {
        let mut spans = Vec::new();
        for block in [1, 3] {
            let prefix = format!("-- inst {function} {block} 0 ");
            let mut rows = data.lines().filter_map(|row| row.strip_prefix(&prefix));
            let (start, end) = rows.next().unwrap().split_once(' ').unwrap();
            assert!(rows.next().is_none());
            let span = start.parse::<usize>().unwrap()..end.parse::<usize>().unwrap();
            assert_eq!(&source[span.clone()], call);
            spans.push(span);
        }
        spans
    };
    let broken_pipe = sites(1);
    let sink = sites(2);
    assert_eq!(broken_pipe, sink);
    assert!(sink[0].end < sink[1].start);
}

#[test]
fn mutable_views_cannot_cross_a_lean_frame_by_value() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("view.alu");
    fs::write(
        &file,
        "fn write(buf: &mut [u8]) -> Unit {
    if buf.len() > 0 { buf[0] = 9u8; }
}

fn throughSlice() -> u8 {
    let mut buffer = [7u8; 3];
    write(&mut buffer[1..3]);
    buffer[1]
}",
    )
    .unwrap();
    let error = export(&file, "throughSlice").unwrap_err();
    assert!(
        error.contains("mutable array aliases") && error.contains("view.alu:7:11"),
        "{error}"
    );
    let error = export(&file, "write").unwrap_err();
    assert!(error.contains("does not support type [u8]"), "{error}");
}

#[test]
fn an_assumed_reply_cannot_replace_the_mutations_of_a_helper() {
    let output = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .args([
            "dump-lean",
            "--item",
            "observe",
            "--assume",
            "forward",
            "verification/loans.alu",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success() && output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("does not support type [u8]") && error.contains("fn forward"),
        "{error}"
    );
}
