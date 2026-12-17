use std::{fs, path::Path, process::Command};

fn export(file: &Path, item: &str) -> Result<String, String> {
    dump_lean(".", item, &[file.to_str().unwrap()])
}

fn dump_lean(dir: &str, item: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .current_dir(dir)
        .args(["dump-lean", "--item", item])
        .args(args)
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
fn machine_exports_the_checked_task_graph_transitions() {
    for (item, params) in [
        ("cancel", "[.array], .unit"),
        ("finish", "[.array, .usize, (.tag "),
        ("step", "[.bytes, .array, .bytes], .bool"),
    ] {
        let data = dump_lean(
            "examples/task-graph/tests/caller",
            item,
            &["--machine", "--locked"],
        )
        .unwrap();
        assert!(data.contains(params));
        assert!(data.contains(".call (.body ") && data.contains(".storeByte "));
        assert!(!data.contains(".assumed "));
    }
}

#[test]
fn machine_follows_each_static_callback_through_forwarding() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("callbacks.alu");
    let source = "
fn yes(n: usize) -> Bool { true }
fn no(n: usize) -> Bool { false }
fn bound(flag: Bool, n: usize) -> Bool { flag }
fn apply(n: usize, f: fn(usize) -> Bool) -> Bool { f(n) }
fn forward(n: usize, f: fn(usize) -> Bool) -> Bool { apply(n, f) }
fn root(n: usize) -> Bool { forward(n, yes) != forward(n, no) }";
    let args = ["--machine", file.to_str().unwrap()];
    fs::write(&file, source).unwrap();
    let dump = dump_lean(".", "root", &args).unwrap();
    let (graph, _) = dump.split_once("theorem checked").unwrap();
    assert!(graph.contains(".constant 1") && graph.contains(".constant 0"));
    assert!(!graph.contains(".handler ") && !graph.contains(".assumed "));
    assert!(
        dump_lean(".", "forward", &args)
            .unwrap_err()
            .contains("callbacks")
    );
    assert!(export(&file, "root").unwrap_err().contains("callbacks"));

    fs::write(&file, source.replace("n, yes", "n, bind(bound, true)")).unwrap();
    let error = dump_lean(".", "root", &args).unwrap_err();
    assert!(error.contains("bound callback arguments"), "{error}");
}

#[test]
fn machine_keeps_refinements_inside_checked_calls() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bounds.alu");
    fs::write(
        &file,
        "
fn at(data: Bytes, i: { n: usize | n < data.len() }) -> u8 { data[i] }
fn root(data: Bytes) -> u8 {
    if data.len() == 0 { return 0u8; }
    at(data, 0)
}",
    )
    .unwrap();
    let args = ["--machine", file.to_str().unwrap()];
    let graph = dump_lean(".", "root", &args).unwrap();
    assert!(graph.contains(".index "));
    assert!(
        dump_lean(".", "at", &args)
            .unwrap_err()
            .contains("refinements")
    );
    let error = dump_lean(".", "root", &["--assume", "at", args[0], args[1]]).unwrap_err();
    assert!(error.contains("refinements"), "{error}");
}

#[test]
fn machine_preserves_record_and_payload_declarations() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("variants.alu");
    let source = "
struct Span implements Copy { start: usize, end: usize }
enum Lookup { End, Invalid(usize) }
enum Problem { Missing, Invalid }
enum Fault { At(usize, Problem) }
fn read(r: Result<Span, Lookup>) -> Result<usize, Fault> {
    match move r {
        Ok(s) => Ok(s.start),
        Err(Lookup.End) => Err(Fault.At(0, Problem.Missing)),
        Err(Lookup.Invalid(n)) => Err(Fault.At(n, Problem.Invalid)),
    }
}";
    let args = ["--machine", file.to_str().unwrap()];
    fs::write(&file, source).unwrap();
    let graph = dump_lean(".", "read", &args).unwrap();
    for schema in [
        format!("(.wordPair {:?})", b"Span"),
        format!(
            "(.numbered {:?} [{:?}, {:?}] 1)",
            b"Lookup", b"End", b"Invalid"
        ),
        format!(
            "(.located {:?} [{:?}] {:?} [{:?}, {:?}])",
            b"Fault", b"At", b"Problem", b"Missing", b"Invalid"
        ),
    ] {
        assert!(graph.contains(&schema), "{graph}");
    }
    assert!(graph.contains("(.variant 0)") && graph.contains(".unwrapField "));
    assert!(graph.contains(".variantCtor 0 [") && graph.contains(".wordField "));

    for declaration in [
        "enum Fault { Here(usize), There(usize) }",
        "enum Fault { At(usize, Problem), Other } enum Problem { Missing }",
        "enum Fault { At(u8) }",
    ] {
        fs::write(
            &file,
            format!("{declaration} fn read() -> Result<usize, Fault> {{ Ok(0) }}"),
        )
        .unwrap();
        let error = dump_lean(".", "read", &args).unwrap_err();
        assert!(
            error.contains("does not support type Result<usize, Fault>"),
            "{error}"
        );
    }
    fs::write(&file, source.replace("end: usize", "end: u8")).unwrap();
    let error = dump_lean(".", "read", &args).unwrap_err();
    assert!(
        error.contains("does not support type Result<Span, Lookup>"),
        "{error}"
    );
}

#[test]
fn only_machine_roots_can_take_a_single_mutable_byte_slice() {
    let loans = "verification/loans.alu";
    for (item, args) in [
        ("checkedWrite", &[loans][..]),
        ("mark", &["--machine", "verification/ranges.alu"]),
        (
            "afterError",
            &["--machine", "--assume", "checkedWrite", loans],
        ),
    ] {
        let error = dump_lean(".", item, args).unwrap_err();
        assert!(error.contains("does not support type [u8]"), "{error}");
    }
}

#[test]
fn machine_tags_preserve_the_enum_declaration_and_variant_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tag.alu");
    fs::write(
        &file,
        "enum Flag { Up, Down } fn up(f: Flag) -> Bool { f != Flag.Down }",
    )
    .unwrap();
    let error = export(&file, "up").unwrap_err();
    assert!(error.contains("does not support type Flag"), "{error}");
    let data = dump_lean(".", "up", &["--machine", file.to_str().unwrap()]).unwrap();
    let tag = format!("(.tag {:?} [{:?}, {:?}])", b"Flag", b"Up", b"Down");
    assert!(data.contains(&tag), "{data}");
    assert!(data.contains(".constant 1") && data.contains(".binary .ne "));

    let error = dump_lean(
        ".",
        "check",
        &["--machine", "tests/programs/signed-record.alu"],
    )
    .unwrap_err();
    assert!(error.contains("does not support type i64"), "{error}");
}

#[test]
fn an_assumed_reply_cannot_replace_mutations_by_a_helper_or_handler() {
    for (item, assumed, file, declaration, ty) in [
        (
            "observe",
            "forward",
            "verification/loans.alu",
            "fn forward",
            "[u8]",
        ),
        (
            "receive",
            "Input.read",
            "verification/reads.alu",
            "fn read",
            "[u8]",
        ),
        (
            "nextIsZero<Reader>",
            "ByteSource<Reader>.next",
            "tests/programs/fallible-cursor.alu",
            "fn next",
            "Reader",
        ),
        (
            "scan",
            "Counter.next",
            "tests/programs/fallible-finite-cursor.alu",
            "fn next",
            "Counter",
        ),
        (
            "scan",
            "Pairs.next",
            "tests/programs/lending-cursor.alu",
            "fn next",
            "Pairs",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .args(["dump-lean", "--item", item, "--assume", assumed, file])
            .output()
            .unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains(&format!("does not support type {ty}")) && error.contains(declaration),
            "{error}"
        );
    }
}

#[test]
fn installed_read_contract_changes_the_graph_and_rejects_an_overcount() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("reads.alu");
    let source = include_str!("../verification/reads.alu");
    let bound = "{ n: usize | n <= into.len() }";
    let key = |source: &str| {
        fs::write(&file, source).unwrap();
        export(&file, "installed")
            .unwrap()
            .lines()
            .find(|line| line.starts_with("-- graph "))
            .unwrap()
            .to_owned()
    };
    let checked = key(source);
    assert_ne!(checked, key(&source.replace(bound, "usize")));
    assert_eq!(checked, key(&source.replace("into", "dest")));

    fs::write(&file, source.replace("Ok(1)", "Ok(3)")).unwrap();
    let error = export(&file, "installed").unwrap_err();
    assert!(
        error.contains("cannot prove the read count fits the destination"),
        "{error}"
    );

    fs::write(&file, source.replace(bound, "{ n: usize | n <= 1 }")).unwrap();
    let error = export(&file, "installed").unwrap_err();
    assert!(
        error.contains("Lean export") && error.contains("result bound"),
        "{error}"
    );
}

#[test]
fn graph_identity_tracks_which_counter_an_installed_handler_borrows() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("split.alu");
    let source = include_str!("../verification/split.alu");
    let key = |source: &str| {
        fs::write(&file, source).unwrap();
        export(&file, "installed")
            .unwrap()
            .lines()
            .find(|line| line.starts_with("-- graph "))
            .unwrap()
            .to_owned()
    };
    let original = key(source);
    assert_eq!(original, key(&source.replace("cursor", "position")));
    assert_ne!(
        original,
        key(&source.replace("&mut cursor, &mut split", "&mut split, &mut cursor"))
    );
}

#[test]
fn write_all_requires_the_checked_count_and_exact_failure_variants() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("writes.alu");
    let source = include_str!("../src/library/writeAll.alu");
    fs::write(&file, source.replace("Stdout.write(data)", "Ok(3)")).unwrap();
    let error = export(&file, "writeAll").unwrap_err();
    assert!(
        error.contains("cannot prove the required count bound"),
        "{error}"
    );

    fs::write(
        &file,
        source.replace("WriteZero(usize)", "WriteZero(usize), Other"),
    )
    .unwrap();
    let error = export(&file, "writeAll").unwrap_err();
    assert!(
        error.contains("Lean export does not support type Result<Unit, WriteFailure>"),
        "{error}"
    );
}

#[test]
fn payload_enum_export_names_the_unsupported_result() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("schedule.alu");
    fs::write(
        &file,
        "enum Launch { Start(usize), Wait, Done }
enum GraphError { Cycle }
fn claim() -> Result<Launch, GraphError> { Ok(Launch.Start(0)) }",
    )
    .unwrap();
    let error = export(&file, "claim").unwrap_err();
    assert!(
        error.contains("Lean export does not support type Result<Launch, GraphError>")
            && error.contains("schedule.alu:3:"),
        "{error}"
    );
}

#[test]
fn record_payload_enum_export_stops_at_the_result_type() {
    let error = export(Path::new("tests/programs/issue-step.alu"), "nextIssue").unwrap_err();
    assert!(
        error.contains("Lean export does not support type Result<Step, DecodeError>")
            && error.contains("issue-step.alu:5:"),
        "{error}"
    );
}

#[test]
fn cursor_export_preserves_the_error_declaration_and_rejects_larger_layouts() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("cursor.alu");
    let source = include_str!("programs/fallible-finite-cursor.alu");
    let scan = |text: &str| {
        fs::write(&file, text).unwrap();
        export(&file, "scan")
    };
    let original = scan(source).unwrap();
    let graph = |data: &str| {
        data.lines()
            .find(|line| line.starts_with("-- graph "))
            .unwrap()
            .to_owned()
    };
    for changed in [
        source.replace("Broken", "Failed"),
        source.replace("Fault", "Other"),
    ] {
        assert_ne!(graph(&original), graph(&scan(&changed).unwrap()));
    }
    let payload = source.replace("Broken }", "Broken, Other(usize) }");
    let error = scan(&payload).unwrap_err();
    assert!(
        error.contains("does not support type Result<Bool, Fault>"),
        "{error}"
    );
    let pair = source
        .replace("left: usize }", "left: usize, seen: Bool }")
        .replace("left: 2 }", "left: 2, seen: false }");
    let error = scan(&pair).unwrap_err();
    assert!(error.contains("does not support type Counter"), "{error}");
}

#[test]
fn lending_export_requires_an_exclusive_whole_record_loan() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("lending.alu");
    let source = include_str!("programs/lending-cursor.alu");
    for (extra, unsupported) in [
        ("fn read(p: Pairs) -> usize { p.at }", "type Pairs"),
        ("fn read(p: &Pairs) -> usize { p.at }", "type &Pairs"),
        (
            "fn read(p: Pairs only { &data, &mut at }) -> usize { p.at }",
            "type Pairs only",
        ),
        (
            "fn read(data: Bytes) -> usize {
                let p = Pairs { data, at: 0 };
                let q = move p;
                q.at
            }",
            "cursor moves",
        ),
        (
            "fn read(data: Bytes) -> Option<Bytes> from data { Some(data) }",
            "type Option<Bytes>",
        ),
    ] {
        fs::write(&file, format!("{source}\n{extra}")).unwrap();
        let error = export(&file, "read").unwrap_err();
        assert!(
            error.contains(&format!("Lean export does not support {unsupported}")),
            "{error}"
        );
    }
    let early = source.replace("pause();", "pause(); discard pairs.next();");
    fs::write(&file, early).unwrap();
    let error = export(&file, "main").unwrap_err();
    assert!(
        error.contains("invalidate borrowed bytes") && error.contains("discard pairs.next()"),
        "{error}"
    );

    let conflict = source.replace("match &saved", "discard pairs.next(); match &saved");
    fs::write(&file, conflict).unwrap();
    let error = export(&file, "nextOrReset").unwrap_err();
    assert!(error.contains("invalidate borrowed bytes"), "{error}");

    let duplicate = "
        fn both(a: &mut Pairs, b: &mut Pairs) -> Unit { a.at = b.at; }
        fn conflict(pairs: &mut Pairs) -> Unit { both(&mut pairs, &mut pairs); }
    ";
    fs::write(&file, format!("{source}{duplicate}")).unwrap();
    let error = export(&file, "conflict").unwrap_err();
    assert!(error.contains("already borrowed"), "{error}");

    let conflict = source.replace(
        "if view.len()",
        "if count == 0 { discard pairs.next(); discard view.len(); break; } if view.len()",
    );
    fs::write(&file, conflict).unwrap();
    let error = export(&file, "scan").unwrap_err();
    assert!(error.contains("invalidate borrowed bytes"), "{error}");
}

#[test]
fn a_shared_trait_receiver_cannot_supply_a_mutable_flag() {
    let file = Path::new("tests/programs/trait-effect.alu");
    let error = export(file, "visit<Silent>").unwrap_err();
    assert!(
        error.contains("does not support type &Silent") && error.contains("fn visit"),
        "{error}"
    );
}

#[test]
fn reader_export_requires_a_concrete_receiver_and_installed_input() {
    let file = Path::new("tests/programs/fallible-cursor.alu");
    for (item, message) in [
        ("nextIsZero", "does not support type &M"),
        ("nextIsZero<Reader>", "unbound Lean operation Input.read"),
        ("scan", "unbound Lean operation Input.read"),
    ] {
        let error = export(file, item).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn signed_comparisons_cannot_use_unsigned_machine_operations() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("signed.alu");
    fs::write(&file, "fn negative(x: Int) -> Bool { x < 0 }").unwrap();
    let error = export(&file, "negative").unwrap_err();
    assert!(error.contains("Int binary operations"), "{error}");
}
