use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

const PILOT: &str = include_str!("../examples/grep.alu");
const PILOT_PROOFS: [&str; 4] = ["main", "search", "matches", "StandardInput.read"];

fn invoke(home: &Path, file: &Path, cmd: &str, args: &[&str]) -> Output {
    // Preload the small input. A rejected edit can exit before a parent write.
    let input = if cmd == "run" {
        let (reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(b"bark\nark\n").unwrap();
        Stdio::from(reader)
    } else {
        Stdio::null()
    };
    Command::new(env!("CARGO_BIN_EXE_alunan"))
        .env("HOME", home)
        .arg(cmd)
        .arg(file)
        .args(args)
        .stdin(input)
        .output()
        .unwrap()
}

fn trace(home: &Path, file: &Path) -> String {
    let out = invoke(home, file, "check", &["--trace"]);
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{text}");
    text
}

#[test]
fn websocket_package_proves_decimal_ports_with_and_without_cached_binaries() {
    // Checking a single binary missed a timeout in the last copy of the URI loop.
    let home = tempfile::tempdir().unwrap();
    let check = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .current_dir("examples/websocket")
            .env("HOME", home.path())
            .args(["check", "--locked", "--trace"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stderr).unwrap()
    };
    let cold = check(&[]);
    for suffix in ["_ipv6 ", "_decimal "] {
        let work: Vec<_> = cold
            .lines()
            .filter(|line| line.starts_with("proof ") && line.contains(suffix))
            .map(|line| line.split_once(" work ").unwrap().1.parse::<u32>().unwrap())
            .collect();
        assert_eq!(work.len(), 4, "{suffix}: {work:?}");
        assert!(
            work[0] > 0 && work.iter().all(|n| *n == work[0]),
            "{work:?}"
        );
    }
    let warm = check(&["--bin", "named"]);
    assert!(
        warm.lines()
            .any(|line| line.starts_with("reuse arithmetic(") && line.contains("_ipv6)"))
    );
}

#[test]
fn incremental_edits_recheck_the_changed_matcher_and_execute_the_new_body() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    fs::write(&file, PILOT).unwrap();
    let first = trace(home, &file);
    for function in PILOT_PROOFS {
        assert!(
            first.contains(&format!("rerun arithmetic({function})")),
            "{first}"
        );
    }
    fs::write(&file, format!("// shifted\n{PILOT}")).unwrap();
    assert_eq!(
        trace(home, &file).matches("reuse arithmetic").count(),
        PILOT_PROOFS.len()
    );
    let prefix = PILOT.replace("start <=", "start == 0 && start <=");
    fs::write(&file, &prefix).unwrap();
    let edited = trace(home, &file);
    assert!(edited.contains("reuse arithmetic(search)"), "{edited}");
    assert!(edited.contains("rerun arithmetic(matches)"), "{edited}");
    let run = |root: &Path| invoke(root, &file, "run", &["ark"]);
    let cached = run(home);
    assert_eq!(cached, run(&home.join("clean")));
    assert_eq!(cached.stdout, b"ark\n");
    assert!(cached.status.success());
    fs::write(&file, PILOT).unwrap();
    assert_eq!(
        trace(home, &file).matches("reuse arithmetic").count(),
        PILOT_PROOFS.len()
    );
    assert_eq!(run(home).stdout, b"bark\nark\n");
}

#[test]
fn incremental_edits_reject_unsafe_code_despite_unchanged_timestamps() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    fs::write(&file, PILOT).unwrap();
    let modified = file.metadata().unwrap().modified().unwrap();
    trace(home, &file);
    for (bad, expected) in [
        (
            PILOT.replace("i < pattern.len()", "i <=pattern.len()"),
            "cannot prove",
        ),
        (PILOT.replace("fn matches(", "fn changed("), "matches"),
        (PILOT.replace("needs Output {", "             {"), "Output"),
    ] {
        assert_eq!(bad.len(), PILOT.len());
        fs::write(&file, &bad).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let check = |root: &Path| invoke(root, &file, "check", &[]);
        let out = check(home);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(out, check(&home.join("clean")));
        if expected == "cannot prove" {
            let text = String::from_utf8_lossy(&out.stderr);
            assert_eq!(
                text.matches("cannot prove the byte index").count(),
                2,
                "{text}"
            );
            assert!(!text.contains("inconclusive"), "{text}");
        }
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(expected),
            "{out:?}"
        );
        assert_eq!(out, invoke(home, &file, "run", &[]));
        assert_eq!(out, invoke(home, &file, "build", &["-o", "unused"]));
    }
}

#[test]
fn disk_cache_ignores_corruption_and_unwritable_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("small.alu");
    fs::write(&file, "fn small() -> usize { 1 + 2 }").unwrap();
    let cache = home
        .join(if cfg!(target_os = "macos") {
            "Library/Caches"
        } else {
            ".cache"
        })
        .join("alunan/proofs-v1");
    assert!(trace(home, &file).contains("rerun arithmetic"));
    let first = |dir| fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
    let entry = first(first(cache.clone()));
    let receipt = fs::read(&entry).unwrap();
    for invalid in [vec![], vec![0; 32], [receipt.as_slice(), b"!"].concat()] {
        fs::write(&entry, invalid).unwrap();
        assert!(trace(home, &file).contains("rerun arithmetic"));
        assert_eq!(fs::read(&entry).unwrap(), receipt);
    }
    let saved = home.join("saved");
    fs::rename(&entry, &saved).unwrap();
    std::os::unix::fs::symlink(&saved, &entry).unwrap();
    assert!(trace(home, &file).contains("rerun arithmetic"));
    assert!(!entry.is_symlink());
    assert_eq!(fs::read(saved).unwrap(), receipt);
    fs::remove_dir_all(&cache).unwrap();
    fs::write(cache, b"unwritable").unwrap();
    assert!(trace(home, &file).contains("could not save arithmetic"));
    assert!(invoke(home, &file, "check", &[]).stderr.is_empty());
}

#[test]
fn disk_cache_isolates_checkouts_and_concurrent_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    for dir in ["one", "two"] {
        fs::create_dir(home.join(dir)).unwrap();
        let file = home.join(dir).join("test.alu");
        fs::write(&file, "fn small() -> usize { 1 + 2 }").unwrap();
        std::thread::scope(|s| {
            let a = s.spawn(|| trace(home, &file));
            let b = s.spawn(|| trace(home, &file));
            assert!(
                [a.join().unwrap(), b.join().unwrap()]
                    .iter()
                    .any(|t| t.contains("rerun arithmetic"))
            );
        });
        assert!(trace(home, &file).contains("reuse arithmetic"));
    }
}

#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn incremental_edits_relink_the_current_native_implementation() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("input.alu");
    let exe = home.join("result");
    fs::write(&file, PILOT).unwrap();
    trace(home, &file);
    fs::write(&file, PILOT.replace("start <=", "start == 0 && start <=")).unwrap();
    let built = invoke(
        home,
        &file,
        "build",
        &["-o", exe.to_str().unwrap(), "--trace"],
    );
    let text = String::from_utf8(built.stderr).unwrap();
    assert!(built.status.success(), "{text}");
    assert!(text.contains("reuse arithmetic(search)"), "{text}");
    assert!(text.contains("rerun arithmetic(matches)"), "{text}");
    let mut child = Command::new(exe)
        .arg("ark")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"bark\nark\n")
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"ark\n");
    assert_eq!(result, invoke(&home.join("clean"), &file, "run", &["ark"]));
}

#[test]
fn contract_diagnostics_match_clean_checks_after_a_stronger_parameter() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/contract-callers.alu");
    let weaker = source.replace("useIt(data: Nonempty)", "useIt(data: Bytes)");
    fs::write(&file, &weaker).unwrap();
    trace(home, &file);
    for prefix in ["", "// moved by one line\n"] {
        fs::write(&file, format!("{prefix}{source}")).unwrap();
        let checked = invoke(home, &file, "check", &[]);
        assert_eq!(checked.status.code(), Some(2));
        assert_eq!(checked, invoke(&home.join("clean"), &file, "check", &[]));
        assert_eq!(checked, invoke(home, &file, "run", &[]));
        assert_eq!(checked, invoke(home, &file, "build", &["-o", "unused"]));
        let message = String::from_utf8(checked.stderr).unwrap();
        assert_eq!(message.matches("cannot prove present").count(), 3);
        for name in ["left", "right", "other"] {
            assert!(message.contains(&format!("useIt({name})")));
        }
        assert!(!message.contains("useIt(data)"));
        let first = if prefix.is_empty() { 6 } else { 7 };
        assert!(message.contains(&format!("source.alu:{first}:11")));
    }
    fs::write(&file, weaker).unwrap();
    trace(home, &file);
}

#[test]
fn refinement_aliases_invalidate_both_the_handler_and_its_callers() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("counts.alu");
    let source = include_str!("programs/count-bounds.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse arithmetic(readAll)"));
    fs::write(&file, source.replace("n <= limit", "n < limit")).unwrap();
    let check = |root: &Path| invoke(root, &file, "check", &[]);
    let cached = check(home);
    assert_eq!(cached.status.code(), Some(2));
    assert_eq!(cached, check(&home.join("clean")));
    let message = String::from_utf8(cached.stderr).unwrap();
    assert!(
        message.contains("AtMost(dst.len()) requires result < dst.len()"),
        "{message}"
    );
    assert!(message.contains("Ok(dst.len())"), "{message}");
    let out = invoke(home, &file, "check", &["--trace"]);
    let log = String::from_utf8(out.stderr).unwrap();
    assert!(
        log.contains("rerun arithmetic(readAll)") && log.contains("reuse arithmetic(byteAt)"),
        "{log}"
    );
}

#[test]
fn reusable_indices_drop_a_cached_equality_when_the_contract_weakens() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("indices.alu");
    let source = include_str!("programs/refill-index.alu").replace(
        "Ok(line[i])",
        "if next > 5 { return Ok(line[i]); } Err(BoundsError)",
    );
    fs::write(&file, &source).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse arithmetic(reuse)"));
    fs::write(&file, source.replace("i == raw && ", "")).unwrap();
    let check = |root: &Path| invoke(root, &file, "check", &[]);
    let cached = check(home);
    assert_eq!(cached.status.code(), Some(2));
    assert_eq!(cached, check(&home.join("clean")));
    assert!(
        String::from_utf8(cached.stderr)
            .unwrap()
            .contains("line[i]")
    );
}

#[test]
fn slice_results_recheck_the_caller_when_a_length_promise_is_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("split.alu");
    let source = include_str!("programs/split-result.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse arithmetic(main)"));
    fs::write(
        &file,
        source.replace("{ left: &mut [u8] | left.len() == mid }", "&mut [u8]"),
    )
    .unwrap();
    let check = |root: &Path| invoke(root, &file, "check", &[]);
    let cached = check(home);
    assert_eq!(cached.status.code(), Some(2));
    assert_eq!(cached, check(&home.join("clean")));
    assert!(
        String::from_utf8(cached.stderr)
            .unwrap()
            .contains("left[1]")
    );
}

#[test]
fn graph_cleanup_tracks_both_report_failures_to_the_current_defer_site() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    for shift in ["", "// prefix\n// café\n"] {
        let source = format!("{shift}{PILOT}");
        fs::write(&file, &source).unwrap();
        let log = trace(home, &file);
        if !shift.is_empty() {
            assert!(log.contains("reuse arithmetic(search)"));
        }
        let cached = invoke(home, &file, "dump-ir", &[]);
        assert!(cached.status.success());
        assert_eq!(cached, invoke(&home.join("clean"), &file, "dump-ir", &[]));
        let dump = String::from_utf8(cached.stdout).unwrap();
        let search = dump
            .split("fn search#")
            .nth(1)
            .unwrap()
            .split("\n\n")
            .next()
            .unwrap();
        let release = source
            .lines()
            .position(|line| line.contains("defer Buffer.free"))
            .unwrap()
            + 1;
        let mut lines = search.lines();
        let mut failures = 0;
        while let Some(call) = lines.next() {
            if !call.contains("call report#") {
                continue;
            }
            let result = call.trim().split_once(':').unwrap().0;
            let edge = lines.next().unwrap();
            assert!(edge.contains(&format!("try {result} -> ok ")), "{edge}");
            let destination = edge
                .split_once(", err ")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap();
            let block = search.split_once(&format!("\n{destination}:\n")).unwrap().1;
            let mut steps = block.lines();
            let free = steps.next().unwrap();
            assert!(
                free.contains("Buffer.free(move ") && free.contains(&format!("@{release}:")),
                "{free}"
            );
            let exit = steps.next().unwrap();
            assert!(exit.contains(&format!("return {result} ")), "{exit}");
            assert_eq!(
                exit.split_once('@').unwrap().1,
                edge.split_once('@').unwrap().1
            );
            failures += 1;
        }
        assert_eq!(failures, 2);
    }
}

#[test]
fn pure_bounds_recheck_eligibility_and_invalidate_only_dependent_contracts() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/pure-bounds.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let revised = source.replace("a <= b", "a < b");
    fs::write(&file, &revised).unwrap();
    let changes = trace(home, &file);
    assert!(changes.contains("rerun arithmetic(min)"), "{changes}");
    for name in ["copyIfFits", "copyPrefix"] {
        assert!(
            changes.contains(&format!("reuse arithmetic({name})")),
            "{changes}"
        );
    }
    let fresh = tempfile::tempdir().unwrap();
    assert_eq!(
        invoke(home, &file, "run", &["a"]),
        invoke(fresh.path(), &file, "run", &["a"])
    );
    for (text, reason) in [
        (
            include_str!("programs/weak-bound.alu").to_owned(),
            "count bound",
        ),
        (
            source.replace("if a <= b { a } else { b }", "min(a,b)"),
            "cyclic",
        ),
        (
            source.replace("if a <= b { a } else { b }", "0"),
            "count bound",
        ),
        (
            source.replace("m == b) } {", "m == b) } needs Suspend {"),
            "effect-free",
        ),
    ] {
        fs::write(&file, text).unwrap();
        let out = invoke(home, &file, "check", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(out, invoke(clean.path(), &file, "check", &[]));
        assert_eq!(out.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
    }
}

#[test]
fn literal_bounds_track_the_interpreted_answer_after_a_transitive_body_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/literal-bound.alu");
    fs::write(&file, source).unwrap();
    assert!(trace(home, &file).contains("evaluate bound room = 3"));
    let equivalent = source.replace("a <= b", "a < b");
    fs::write(&file, &equivalent).unwrap();
    let check = trace(home, &file);
    assert!(
        check.contains("evaluate bound room = 3") && check.contains("reuse arithmetic(main)"),
        "{check}"
    );
    let changed = source.replace("n - 1", "0");
    fs::write(&file, &changed).unwrap();
    let stale = invoke(home, &file, "check", &["--trace"]);
    let text = String::from_utf8_lossy(&stale.stderr);
    assert!(
        text.contains("evaluate bound room = 0") && text.contains("rerun arithmetic(main)"),
        "{text}"
    );
    assert_eq!(stale.status.code(), Some(2));
    let clean = tempfile::tempdir().unwrap();
    assert_eq!(
        invoke(home, &file, "check", &[]),
        invoke(clean.path(), &file, "check", &[])
    );
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]).stdout, b"abc\n");
}

#[test]
fn text_search_rechecks_return_dependencies_after_a_lifetime_edit() {
    let source = include_str!("programs/text-search-owner.alu");
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]).stdout, b"\xc3\xa9\n");
    fs::write(
        &file,
        source.replace("from source", "from { source, pattern }"),
    )
    .unwrap();
    let warm = invoke(home, &file, "check", &[]);
    let clean = tempfile::tempdir().unwrap();
    assert_eq!(warm, invoke(clean.path(), &file, "check", &[]));
    assert_eq!(warm.status.code(), Some(2));
    let err = String::from_utf8_lossy(&warm.stderr);
    assert!(
        err.contains("Buffer.free(move pattern") && err.contains("still needs the bytes"),
        "{err}"
    );
}

#[test]
fn matcher_and_emit_rebind_handlers_after_an_effect_argument_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/emit.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for edit in [
        source.replace("Emit<usize>.emit(2)", "Emit<Bytes>.emit(2)"),
        source.replace("Emit<Count>", "Emit<usize>"),
        source.replace("b\"found\"", "b\"changed\""),
    ] {
        fs::write(&file, &edit).unwrap();
        let run = |root: &Path| invoke(root, &file, "run", &[]);
        let cached = run(home);
        assert_eq!(cached, run(&home.join("fresh")));
        if edit.contains("Emit<Bytes>.emit(2)") {
            assert!(
                String::from_utf8_lossy(&cached.stderr).contains("expected Bytes, found usize")
            );
        } else {
            assert!(cached.status.success(), "{cached:?}");
            assert_eq!(
                cached.stdout,
                if edit.contains("changed") {
                    &b"changed\n"[..]
                } else {
                    b"found\n"
                }
            );
        }
    }
}

#[test]
fn matcher_and_emit_recheck_and_execute_edited_trait_methods() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/matcher.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (n, (edit, code)) in [
        (
            source.replace("line[0] == self.byte", "line[0] != self.byte"),
            1,
        ),
        (source.replace("line.len() > 0 && line[0]", "line[0]"), 2),
        (source.to_string(), 0),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&file, edit).unwrap();
        let run = |root: &Path| invoke(root, &file, "run", &[]);
        let cached = run(home);
        assert_eq!(cached, run(&home.join(format!("fresh-{n}"))));
        assert_eq!(cached.status.code(), Some(code), "{cached:?}");
    }
}

#[test]
fn library_policies_recheck_both_sides_of_an_edited_field_bound() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/positive-id.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (bound, reason) in [
        ("n >= 0", "subtraction stays nonnegative"),
        ("n > 1", "PositiveId requires value > 1"),
    ] {
        fs::write(&file, source.replace("n > 0", bound)).unwrap();
        let cached = invoke(home, &file, "check", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(cached, invoke(clean.path(), &file, "check", &[]));
        assert_eq!(cached.status.code(), Some(2));
        let diagnostic = String::from_utf8_lossy(&cached.stderr);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert!(trace(home, &file).contains("reuse arithmetic(index)"));
}

#[test]
fn map_err_rechecks_payload_types_and_variant_order() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/map-err.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (edit, code) in [
        (
            source.replace(
                "Read(ReadError),\n    Decode(Utf8Error)",
                "Decode(Utf8Error),\n    Read(ReadError)",
            ),
            0,
        ),
        (
            source.replace("OutputFailure = WriteError", "OutputFailure = ReadError"),
            2,
        ),
    ] {
        fs::write(&file, edit).unwrap();
        let cached = invoke(home, &file, "run", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        assert_eq!(cached.status.code(), Some(code), "{cached:?}");
        if code == 0 {
            assert_eq!(cached.stdout, b"bark\nark\n\n");
        } else {
            assert!(
                String::from_utf8_lossy(&cached.stderr)
                    .contains("expects ReadError, found WriteError")
            );
        }
    }
}

#[test]
fn literal_predicates_share_work_only_for_equal_inputs_in_one_caller() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/literal-repeat.alu");
    fs::write(&file, source).unwrap();
    let first = trace(home, &file);
    assert_eq!(
        first.matches("evaluate predicate valid").count(),
        1,
        "{first}"
    );
    assert_eq!(
        first.matches("evaluate predicate header").count(),
        1,
        "{first}"
    );

    let two_callers = format!(
        r#"{source}
        fn another() -> Token {{ b"abc" }}
    "#
    );
    fs::write(&file, two_callers).unwrap();
    assert_eq!(
        trace(home, &file)
            .matches("evaluate predicate valid")
            .count(),
        2
    );

    let repeated = source
        .replace(r#"b"a\x62c""#, r#"b"abc""#)
        .replace("abc", &"a".repeat(128));
    fs::write(&file, &repeated).unwrap();
    trace(home, &file);
    for (edit, message, count) in [
        (
            include_str!("programs/literal-repeat-invalid.alu").to_owned(),
            "valid rejects this byte literal",
            2,
        ),
        (
            source.replace("== b'a'", "== b'z'"),
            "header rejects this byte literal",
            1,
        ),
        (
            repeated.replacen(&"a".repeat(128), &"b".repeat(128), 1),
            "evaluation budget exhausted",
            2,
        ),
    ] {
        fs::write(&file, edit).unwrap();
        let cached = invoke(home, &file, "check", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(cached, invoke(clean.path(), &file, "check", &[]));
        assert_eq!(cached.status.code(), Some(2));
        let errors = String::from_utf8(cached.stderr).unwrap();
        assert_eq!(errors.matches(message).count(), count, "{errors}");
        if count == 2 && message.starts_with("valid") {
            assert!(errors.contains("let first:") && errors.contains("let second:"));
        }
    }
}

#[test]
fn literal_predicates_follow_edits_to_a_transitive_callee() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/literal-pattern.alu");
    fs::write(&file, source).unwrap();
    let first = trace(home, &file);
    assert_eq!(
        first.matches("evaluate predicate valid").count(),
        3,
        "{first}"
    );
    assert!(trace(home, &file).contains("reuse arithmetic(hasNewline)"));
    for (edit, code) in [
        (source.replace("b'\\n'", "b'w'"), 2),
        (source.replace("b\"two\"", "b\"tw\\n\""), 2),
        (source.to_owned(), 0),
    ] {
        fs::write(&file, edit).unwrap();
        let cached = invoke(home, &file, "run", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        assert_eq!(cached.status.code(), Some(code), "{cached:?}");
        if code == 0 {
            assert_eq!(cached.stdout, b"one\ntwo\nthree\n");
        } else {
            assert!(
                String::from_utf8_lossy(&cached.stderr).contains("valid rejects this byte literal")
            );
        }
    }
}

#[test]
fn returned_predicates_recheck_callers_after_a_weaker_promise() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/returned-pattern.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse arithmetic(valid)"));
    for (edit, code) in [
        (
            source.replace("-> Pattern needs Choose", "-> Bytes needs Choose"),
            2,
        ),
        (source.replace("if valid(p)", "if !valid(p)"), 2),
        (source.to_owned(), 0),
    ] {
        fs::write(&file, edit).unwrap();
        let cached = invoke(home, &file, "run", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        assert_eq!(cached.status.code(), Some(code), "{cached:?}");
        if code == 0 {
            assert_eq!(cached.stdout, b"aa\nfallback\n");
        } else {
            assert!(String::from_utf8_lossy(&cached.stderr).contains("cannot prove valid"));
        }
    }
}

#[test]
fn checked_paths_invalidate_shared_checks_when_one_rule_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/shared-rule.alu");
    for (edit, code) in [
        (source.to_owned(), 0),
        (
            source.replace("startsWith(raw, b'a')", "startsWith(raw, b's')"),
            1,
        ),
        (source.replace(" || !auditName(raw)", ""), 2),
        (source.to_owned(), 0),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for (verb, args) in [
            ("run", &["api/hits.log"][..]),
            ("dump-ir", &[]),
            ("dump-c", &[]),
        ] {
            let output = invoke(home, &file, verb, args);
            assert_eq!(output, invoke(clean.path(), &file, verb, args));
            if verb == "run" {
                assert_eq!(output.status.code(), Some(code));
            } else if code == 2 {
                assert!(String::from_utf8_lossy(&output.stderr).contains("cannot prove auditName"));
            } else if verb == "dump-ir" {
                let graph = String::from_utf8(output.stdout).unwrap();
                assert_eq!(graph.matches("call logName#").count(), 1);
                assert_eq!(
                    graph.matches("call auditName#").count(),
                    usize::from(code == 1)
                );
            }
        }
    }
}

#[test]
fn merged_predicates_recheck_each_possible_origin_after_a_branch_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/merged-pattern.alu");
    fs::write(&file, source).unwrap();
    let first = trace(home, &file);
    assert_eq!(
        first.matches("evaluate predicate valid").count(),
        4,
        "{first}"
    );
    for literal in ["fallback", "other", "first", "empty"] {
        let edit = source.replace(&format!("b\"{literal}\""), "b\"#\"");
        fs::write(&file, edit).unwrap();
        let checked = invoke(home, &file, "run", &["ark"]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(checked, invoke(clean.path(), &file, "run", &["ark"]));
        assert_eq!(checked.status.code(), Some(2), "{checked:?}");
        assert!(
            String::from_utf8_lossy(&checked.stderr).contains("valid rejects this byte literal")
        );
    }
}

#[test]
fn paired_errors_check_narrowed_and_missing_index_guards_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/paired-buffer.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse arithmetic(main)"));
    for (edit, code) in [
        (source.replace("n < 2", "n <= 2"), 2),
        (source.replace("n < 2 && ", ""), 2),
        (source.replace("match &result", "match move result"), 2),
        (source.to_owned(), 0),
    ] {
        fs::write(&file, edit).unwrap();
        let checked = invoke(home, &file, "run", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(checked, invoke(clean.path(), &file, "run", &[]));
        assert_eq!(checked.status.code(), Some(code), "{checked:?}");
    }
}

#[test]
fn finish_outcomes_rebuild_specializations_and_reject_swapped_error_types() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/finish-count.alu");
    for (edit, code, rejected) in [
        (source.to_owned(), 0, false),
        (source.replace("Ok(7)", "Ok(8)"), 2, false),
        (
            source.replace("Int, ReadError, CloseError", "Int, CloseError, ReadError"),
            2,
            true,
        ),
        (source.replace("CloseError", "WriteFailure"), 0, false),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["run", "dump-ir", "dump-c"] {
            let cached = invoke(home, &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            if rejected {
                assert!(
                    String::from_utf8_lossy(&cached.stderr)
                        .contains("cannot propagate FinishError")
                );
            } else {
                assert!(cached.stderr.is_empty(), "{cached:?}");
            }
            if verb == "run" {
                assert_eq!(cached.status.code(), Some(code), "{cached:?}");
            }
        }
    }
}

#[test]
fn finish_owned_rechecks_cleanup_loans_and_discarded_fields_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/finish-string.alu");
    for (edit, expected) in [
        (source.to_owned(), ""),
        (
            source.replace(
                "match move result",
                "discard Stdout.line(bytes(before)); match move result",
            ),
            "invalidate borrowed bytes",
        ),
        (
            include_str!("programs/finish-discard.alu").to_owned(),
            "discard the cleanup owner",
        ),
        (include_str!("programs/finish-owned.alu").to_owned(), ""),
        (source.to_owned(), ""),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["run", "dump-ir", "dump-c"] {
            let cached = invoke(dir.path(), &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            assert_eq!(cached.status.success(), expected.is_empty(), "{cached:?}");
            assert!(String::from_utf8_lossy(&cached.stderr).contains(expected));
        }
    }
}

#[test]
fn result_transfer_rechecks_edited_parameter_types_and_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/result-transfer.alu");
    for (edit, expected) in [
        (source.to_owned(), ""),
        (
            source.replace("mut outcome:", "outcome:"),
            "borrow it exclusively",
        ),
        (
            source.replace("    move pending", "    return Err(OutOfMemory);"),
            "without String.free",
        ),
        (source.replace("pending\"", "updated\""), ""),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["run", "dump-ir", "dump-c"] {
            let cached = invoke(dir.path(), &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            assert_eq!(cached.status.success(), expected.is_empty(), "{cached:?}");
            assert!(String::from_utf8_lossy(&cached.stderr).contains(expected));
        }
    }
}

#[test]
fn record_fields_invalidate_checks_after_reordering_or_weakening_a_field() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/record-fields.alu");
    for (edit, expected) in [
        (source.to_owned(), ""),
        (
            source.replace(
                "line: Positive,\n    text: Nonempty",
                "text: Nonempty,\n    line: Positive",
            ),
            "",
        ),
        (
            source.replace("line: Positive", "line: usize"),
            "subtraction stays nonnegative",
        ),
        (
            source.replace("text: Nonempty", "text: Bytes"),
            "cannot prove present",
        ),
        (source.replace("text: raw", "text: b\"edited\""), ""),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["run", "dump-ir", "dump-c"] {
            let cached = invoke(dir.path(), &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            assert_eq!(cached.status.success(), expected.is_empty(), "{cached:?}");
            assert!(String::from_utf8_lossy(&cached.stderr).contains(expected));
        }
    }
}

#[test]
fn typed_remainders_follow_added_fields_while_only_keeps_its_selection() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/typed-remainders.alu");
    let extended = source
        .replace("file: &str", "extra: Bool, file: &str")
        .replace("file: \"log\"", "extra: true, file: \"log\"");
    let fixed = extended
        .replace("pattern, ..stats", "pattern, extra, ..stats")
        .replace("pattern, file, ..last", "pattern, file, extra, ..last")
        .replace(
            "without { pattern, file }",
            "without { pattern, file, extra }",
        );
    for (edit, ok) in [
        (source, true),
        (&extended, false),
        (&fixed, true),
        (source, true),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["run", "dump-ir", "dump-c"] {
            let cached = invoke(dir.path(), &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            assert_eq!(cached.status.success(), ok, "{cached:?}");
            if !ok {
                assert!(String::from_utf8_lossy(&cached.stderr).contains("extra"));
            }
        }
    }
}

#[test]
fn owned_remainder_rechecks_cleanup_when_another_owner_joins_the_struct() {
    let source = include_str!("programs/owned-remainder.alu");
    let extra = source
        .replace("data: Buffer<A>,", "extra: Buffer<A>, data: Buffer<A>,")
        .replace(
            "State { label:",
            "let another: Buffer<A> = Buffer.empty(); State { extra: move another, label:",
        );
    let fixed = extra.replace(
        "let { label, ..stats } = move pending;",
        "let { extra, label, ..stats } = move pending; Buffer.free(move extra,alloc);",
    );
    let leaked = fixed.replace("Buffer.free(move extra,alloc);", "");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, reason) in [
        (source, ""),
        (&extra, "expected State without"),
        (&fixed, ""),
        (&leaked, "without Buffer.free"),
        (source, ""),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["run", "dump-ir", "dump-c"] {
            let cached = invoke(dir.path(), &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            assert_eq!(cached.status.success(), reason.is_empty(), "{cached:?}");
            assert!(
                String::from_utf8_lossy(&cached.stderr).contains(reason),
                "{cached:?}"
            );
        }
    }
}

#[test]
fn handoff_checks_the_actual_break_edge_even_after_a_successful_check() {
    let source = include_str!("programs/handoff-dead-break.alu");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let two_breaks = source.replace(
        "Events.tick();\n        if",
        "Events.tick(); if state.n == 42 { break; }\n        if",
    );
    let counter = source
        .replace("    loop {", "    let mut i = 0; loop {")
        .replace(
            "if flag && !flag { break; }",
            "if i == 2 { break; } i += 1;",
        );
    for (edit, ok) in [
        (source.replace("flag && !flag", "flag"), true),
        (source.to_owned(), false),
        (two_breaks, true),
        (counter, true),
        (
            source.replace("flag && !flag", "flag != true && flag != false"),
            false,
        ),
        (source.replace("flag && !flag", "!flag"), true),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            let cached = invoke(dir.path(), &file, "check", &[]);
            assert_eq!(cached, invoke(clean.path(), &file, "check", &[]));
            assert_eq!(cached.status.success(), ok, "{cached:?}");
            if !ok {
                assert!(String::from_utf8_lossy(&cached.stderr).contains("reachable break"));
            }
        }
    }
}

#[test]
fn receiver_fields_recheck_callers_after_a_signature_edit() {
    let source = include_str!("programs/receiver-fields.alu");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [
        (source.to_owned(), true),
        (
            source.replace("self only { &pattern }", "self only { &pattern, &file }"),
            false,
        ),
        (
            source.replace("self only { &pattern }", "self only { &count, &pattern }"),
            true,
        ),
        (
            source.replace(
                "file: &str, count: Positive, pattern: Bytes",
                "pattern: Bytes, count: Positive, file: &str",
            ),
            true,
        ),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["run", "dump-ir", "dump-c"] {
            let cached = invoke(dir.path(), &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            assert_eq!(cached.status.success(), ok, "{cached:?}");
            if !ok {
                assert!(
                    String::from_utf8_lossy(&cached.stderr).contains("lacks required field `file`")
                );
            }
        }
    }
}

#[test]
fn permission_aliases_recheck_source_changes_with_unchanged_function_bodies() {
    let source = include_str!("programs/permission-aliases.alu");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [
        (source.to_owned(), true),
        (
            source.replace("from self.buffer", "from {self.buffer, self.pattern}"),
            false,
        ),
        (
            source.replace("&buffer, &pattern", "&pattern, &buffer"),
            true,
        ),
        (
            source.replace("from state.buffer", "from state.pattern"),
            false,
        ),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for verb in ["check", "run", "dump-c"] {
            let cached = invoke(dir.path(), &file, verb, &[]);
            assert_eq!(cached, invoke(clean.path(), &file, verb, &[]));
            assert_eq!(cached.status.success(), ok, "{cached:?}");
        }
    }
}

#[test]
fn mixed_field_borrows_recheck_the_callers_index_when_a_method_can_change_it() {
    let bad = include_str!("programs/mixed-stale.alu");
    let good = bad
        .replace("&mut next", "&mut active")
        .replace("self.next = 2", "self.active = false");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [(good.as_str(), true), (bad, false), (&good, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "check", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "check", &[]));
        assert_eq!(cached.status.success(), ok, "{cached:?}");
        if !ok {
            assert!(String::from_utf8_lossy(&cached.stderr).contains("byte index"));
        }
    }
}

#[test]
fn mixed_field_borrows_erase_named_references_and_recheck_earlier_writes() {
    let source = include_str!("programs/held-fields.alu");
    let direct = source
        .replace("let line = &row.buffer;", "")
        .replace("line.*", "row.buffer")
        .replace("let file = &mut row.file;", "")
        .replace("file.*", "row.file")
        .replace("let all = &mut row;", "")
        .replace("scan(all);", "scan(&mut row);")
        .replace("let count = &mut all.count;", "")
        .replace("count.*", "row.count")
        .replace("all.count", "row.count");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    fs::write(&file, direct).unwrap();
    let expected = invoke(dir.path(), &file, "dump-c", &[]);
    assert!(expected.status.success(), "{expected:?}");
    for (edit, ok) in [
        (source.to_owned(), true),
        (
            source.replace("row.visit();", "let whole = &mut row; whole.visit();"),
            false,
        ),
        (source.to_owned(), true),
    ] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "dump-c", &[]));
        if ok {
            assert_eq!(cached, expected);
        } else {
            assert!(String::from_utf8_lossy(&cached.stderr).contains("conflicting borrow"));
        }
    }
}

#[test]
fn method_exits_recheck_the_receiver_after_a_permission_edit() {
    let source = include_str!("programs/method-exits.alu");
    let changed = source
        .replace("let pattern =", "let mut pattern =")
        .replace("accepts(&self)", "accepts(&mut self)");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [(source, true), (changed.as_str(), false), (source, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "dump-c", &[]));
        assert_eq!(cached.status.success(), ok, "{cached:?}");
        if !ok {
            assert!(String::from_utf8_lossy(&cached.stderr).contains("read-only validator"));
        }
    }
}

#[test]
fn named_lifetimes_erase_to_the_same_code_and_recheck_new_dependencies() {
    let source = include_str!("programs/named-lifetimes.alu");
    let explicit = source
        .replace(
            "longest<'a>(left: &'a [u8], right: &'a [u8]) -> &'a [u8]",
            "longest(left: &[u8], right: &[u8]) -> &[u8] from { left, right }",
        )
        .replace(
            "scan<'buf>(self only { &pattern, &'buf buffer, &mut count }) -> Option<&'buf [u8]>",
            "scan(self only { &pattern, &buffer, &mut count }) -> Option<&[u8] from self.buffer>",
        );
    let changed = source.replace("&pattern,", "&'buf pattern,");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    fs::write(&file, explicit).unwrap();
    let expected = invoke(dir.path(), &file, "dump-c", &[]);
    assert!(expected.status.success(), "{expected:?}");
    for (edit, ok) in [(source, true), (changed.as_str(), false), (source, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "dump-c", &[]));
        if ok {
            assert_eq!(cached, expected);
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&cached.stderr).contains("invalidate borrowed bytes"));
        }
    }
}

#[test]
fn stored_lifetimes_recheck_the_call_when_the_key_joins_the_return_lifetime() {
    let src = include_str!("programs/window.alu");
    let changed = src.replace("&'key [u8]", "&'data [u8]");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [(src, true), (changed.as_str(), false), (src, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "run", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        if ok {
            assert!(cached.status.success(), "{cached:?}");
            assert_eq!(cached.stdout, b"xx\n");
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&cached.stderr).contains("invalidate borrowed bytes"));
        }
    }
}

#[test]
fn callback_lifetimes_recheck_changes_to_an_implementation_source() {
    let source = include_str!("programs/callback-lifetimes.alu");
    let wrong = source.replace("from left { left }", "from right { right }");
    let renamed = source.replace("'line", "'item");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    fs::write(&file, source).unwrap();
    let baseline = invoke(dir.path(), &file, "dump-c", &[]);
    assert!(baseline.status.success(), "{baseline:?}");
    for (edit, ok) in [(&renamed, true), (&wrong, false), (&renamed, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "dump-c", &[]));
        if ok {
            assert_eq!(cached, baseline);
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&cached.stderr).contains("borrows from argument 2"));
        }
    }
}

#[test]
fn field_storage_rechecks_a_view_when_a_method_gains_write_access() {
    let source = include_str!("programs/field-storage.alu");
    let changed = source.replace("only { &mut count }", "only { &mut count, &mut data }");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [(source, true), (changed.as_str(), false), (source, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "run", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        if ok {
            assert_eq!(cached.stdout, b"data\nlabel\n");
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&cached.stderr).contains("invalidate borrowed bytes"));
        }
    }
}

#[test]
fn field_writes_recheck_which_field_changes_after_a_view() {
    let source = include_str!("programs/field-writes.alu");
    let changed = source.replace("state.rename();", "state.data.clear();");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [(source, true), (changed.as_str(), false), (source, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "run", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        if ok {
            assert!(cached.status.success(), "{cached:?}");
            assert_eq!(cached.stdout, b"data\nlabel\n");
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&cached.stderr).contains("invalidate borrowed bytes"));
        }
    }
}

#[test]
fn field_growth_rechecks_a_lost_brand_and_erases_its_name() {
    let src = include_str!("programs/field-growth.alu");
    let renamed = src.replace("<P>", "<Pool>");
    let erased = src.replace("&mut State<P>", "&mut State");
    compare_erased_names(src, &renamed, &erased, "name the allocator identity");
}

#[test]
fn method_growth_rechecks_the_impl_argument_and_erases_its_name() {
    let src = include_str!("programs/method-growth.alu");
    let renamed = src.replace("<S>", "<Scratch>");
    let wrong = src.replace("impl<S> State<S>", "impl<S> State<T>");
    compare_erased_names(src, &renamed, &wrong, "expected allocator identity `S`");
}

fn compare_erased_names(src: &str, renamed: &str, invalid: &str, reason: &str) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    fs::write(&file, src).unwrap();
    let baseline = invoke(dir.path(), &file, "dump-c", &[]);
    assert!(baseline.status.success(), "{baseline:?}");
    for (edit, ok) in [(renamed, true), (invalid, false), (renamed, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "dump-c", &[]));
        if ok {
            assert_eq!(cached, baseline);
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&cached.stderr).contains(reason));
        }
    }
}

#[test]
fn borrowed_pairs_recheck_a_move_across_the_last_match() {
    let source = include_str!("programs/borrow-pair.alu");
    let transfer = "    let (count, byte) = move outcomes;\n";
    let stale = source
        .replace(transfer, "")
        .replace("    let valid", &format!("{transfer}    let valid"));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    for (edit, ok) in [(source, true), (stale.as_str(), false), (source, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "run", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        if ok {
            assert!(cached.status.success(), "{cached:?}");
            assert_eq!(cached.stdout, b"abc\n");
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(
                String::from_utf8_lossy(&cached.stderr).contains("conflicting borrow of result")
            );
        }
    }
}

#[test]
fn borrowed_remainders_erase_to_direct_access_and_recheck_the_last_use() {
    let source = include_str!("programs/borrow-rest.alu");
    let direct = source
        .replace("let { code, ..rest } = &mut row;", "")
        .replace("code.*", "row.code")
        .replace("let { active, ..remaining } = &mut rest;", "")
        .replace("active.*", "row.active")
        .replace("let n = &mut remaining.n;", "")
        .replace("n.*", "row.n")
        .replace("rest.", "row.")
        .replace("remaining.", "row.")
        .replace("&remaining)", "&row)");
    let stale = source.replace("row.active = true;", "row.n = 2;");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    fs::write(&file, direct).unwrap();
    let expected = invoke(dir.path(), &file, "dump-c", &[]);
    assert!(expected.status.success(), "{expected:?}");
    for (edit, ok) in [(source, true), (stale.as_str(), false), (source, true)] {
        fs::write(&file, edit).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(cached, invoke(clean.path(), &file, "dump-c", &[]));
        if ok {
            assert_eq!(cached, expected);
        } else {
            assert_eq!(cached.status.code(), Some(2));
            assert!(
                String::from_utf8_lossy(&cached.stderr).contains("conflicting borrow of field `n`")
            );
        }
    }
}

#[test]
fn window_parameters_recheck_changed_lifetimes_and_erase_renamings() {
    let src = include_str!("programs/window-parameter.alu");
    let renamed = src
        .replace("'line", "'row")
        .replace("'x,", "'item,")
        .replace("&'x ", "&'item ");
    let wrong = src.replace("&Window<'line, 'k>", "&Window<'k, 'line>");
    compare_erased_names(src, &renamed, &wrong, "argument 1.key");
}

#[test]
fn stored_allocator_rechecks_the_source_and_erases_both_names() {
    let src = include_str!("programs/stored-allocator.alu");
    let renamed = src
        .replace("'line", "'bytes")
        .replace(", S>", ", Storage>")
        .replace("<S>", "<Storage>");
    let wrong = src.replace(
        "let source = state.save(pool);",
        "let source = state.data.bytes();",
    );
    compare_erased_names(src, &renamed, &wrong, "`state.data` is outside");
}

#[test]
fn commands_recheck_edits_that_switch_the_input_loop_and_handler() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let line = include_str!("../examples/line.alu");
    let stream = include_str!("../examples/stream.alu");
    let broken = line.replace("with Terminal", "with BrokenPipe");
    for (source, status, expected) in [
        (line, 0, "bark\nark\n"),
        (stream, 0, "bark\nark\n"),
        (&broken, 2, ""),
        (line, 0, "bark\nark\n"),
    ] {
        fs::write(&file, source).unwrap();
        let clean = tempfile::tempdir().unwrap();
        let cached = invoke(dir.path(), &file, "dump-c", &[]);
        assert!(cached.status.success(), "{cached:?}");
        assert_eq!(cached, invoke(clean.path(), &file, "dump-c", &[]));
        let result = invoke(dir.path(), &file, "run", &["ark"]);
        assert_eq!(result.status.code(), Some(status));
        assert_eq!(result.stdout, expected.as_bytes());
        assert_eq!(result, invoke(clean.path(), &file, "run", &["ark"]));
    }
}

#[test]
fn arena_brands_erase_but_exclusive_access_is_rechecked() {
    let src = include_str!("programs/arena.alu");
    compare_erased_names(
        src,
        &src.replace("scratch<S>", "scratch<Local>"),
        &src.replace("fill(scratch)", "pool.reset(); fill(scratch)"),
        "already borrowed",
    );
}

#[test]
fn effect_sets_recheck_a_widened_contract_and_erase_alias_names() {
    let source = include_str!("programs/effect-sets.alu");
    let explicit = source
        .replace(
            "needs PrintWith<A>",
            "needs Alloc<A>, Free<A>, Emit<Bytes>, Stdout",
        )
        .replace("needs Output<Bytes>", "needs Emit<Bytes>, Stdout")
        .replace(
            "needs Growth<A>, Terminal",
            "needs Alloc<A>, Free<A>, Stdout",
        )
        .replace("needs Terminal", "needs Stdout");
    let wider = source.replace(
        "Output<Bytes>, Terminal;",
        "Output<Bytes>, Terminal, Reset;",
    );
    compare_erased_names(source, &explicit, &wider, "report requires Reset");
}

#[test]
fn policy_constants_recheck_edited_rules_even_when_the_alias_stays_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("topics.alu");
    let source = include_str!("programs/policy-constants.alu");
    let changed = source.replacen("b\"app/\"", "b\"api/\"", 1);
    let broken = source.replace("App.prefix", "App.missing");
    for (program, success, out) in [
        (source, true, "metrics\napp/hits\naudit\napp/hits\n"),
        (changed.as_str(), true, ""),
        (broken.as_str(), false, ""),
        (source, true, "metrics\napp/hits\naudit\napp/hits\n"),
    ] {
        fs::write(&src, program).unwrap();
        let clean = tempfile::tempdir().unwrap();
        for cmd in ["run", "dump-c"] {
            let cached = invoke(dir.path(), &src, cmd, &[]);
            assert_eq!(cached, invoke(clean.path(), &src, cmd, &[]));
            assert_eq!(cached.status.success(), success, "{cached:?}");
            if cmd == "run" {
                assert_eq!(cached.stdout, out.as_bytes());
            }
            if !success {
                assert!(String::from_utf8_lossy(&cached.stderr).contains("no constant `missing`"));
            }
        }
    }
}

#[test]
fn policy_generic_rechecks_the_contract_and_erases_the_type_alias() {
    let source = include_str!("programs/policy-generic.alu");
    compare_erased_names(
        source,
        &source.replace("send<App>", "send<Metrics>"),
        &source.replace("send<App>", "send<Missing>"),
        "unknown policy type",
    );
}

#[test]
fn policy_effect_rechecks_the_forwarded_handler_after_an_alias_edit() {
    let source = include_str!("programs/policy-effect.alu");
    compare_erased_names(
        source,
        &source.replace("needs Posting<S>", "needs Publish<S>"),
        &source.replace("Posting<App>, Publish<Audit>", "Posting<App>"),
        "relay<Audit> requires Publish<Audit>",
    );
}

#[test]
fn policy_refinement_rechecks_a_literal_when_the_type_changes_its_prefix() {
    let source = include_str!("programs/policy-refinement.alu");
    compare_erased_names(
        source,
        &source.replace("send<App>", "send<Metrics>"),
        &source.replacen("b\"app/\"", "b\"api/\"", 1),
        "topicMatches<Metrics> rejects this byte literal",
    );
}

#[test]
fn policy_operation_rechecks_the_handlers_return_contract() {
    let source = include_str!("programs/policy-operation.alu");
    compare_erased_names(
        source,
        &source.replace("Topic<App>", "Topic<Metrics>"),
        &source.replace("Topic<Metrics> needs", "Topic<Audit> needs"),
        "Log does not match Publish<Metrics>.send",
    );
}

#[test]
fn scoped_paths_recheck_the_literal_after_changing_its_glob() {
    let source = include_str!("programs/scoped-paths.alu");
    compare_erased_names(
        source,
        &source.replace("ScopedPath", "CheckedName"),
        &source.replace("*/*.log", "security/*.log"),
        "pathMatches<Logs> rejects this byte literal",
    );
}

#[test]
fn failed_close_rechecks_a_retry_after_the_transfer() {
    let src = include_str!("programs/failed-close.alu");
    compare_erased_names(
        src,
        &src.replace("file: File<S>", "owner: File<S>")
            .replace("= move file;", "= move owner;"),
        &src.replace(
            "let closed = File.close(move file, alloc);",
            "let closed = File.close(move file, alloc); discard File.close(move file, alloc);",
        ),
        "use of a moved struct",
    );
}

#[test]
fn acquisition_rechecks_a_new_exit_before_close() {
    let source = include_str!("programs/acquire.alu");
    compare_erased_names(
        source,
        &source.replace("pending", "opened"),
        &source.replace(
            "File.close(move file, alloc);\n    (move result)?;",
            "(move result)?;\n    File.close(move file, alloc);",
        ),
        "releasing or transferring field `scratch`",
    );
}

#[test]
fn pending_close_rechecks_the_retry_owner_after_an_edit() {
    let src = include_str!("programs/pending-close.alu");
    compare_erased_names(
        src,
        &src.replace("again", "returnedPending"),
        &src.replace("release(move again, alloc)", "release(move pending, alloc)"),
        "use of a moved struct",
    );
}

#[test]
fn deferred_owner_rechecks_errdefer_changed_to_defer() {
    let src = include_str!("programs/deferred-owner.alu");
    compare_erased_names(
        src,
        &src.replace("message", "outgoing"),
        &src.replace("errdefer", "defer"),
        "owner already reserved by defer",
    );
}

#[test]
fn scalar_union_rechecks_coverage_after_changing_a_member() {
    let source = include_str!("programs/scalar-union.alu");
    compare_erased_names(
        source,
        &source.replace("Bool | u8;", "u8 | Bool | u8;"),
        &source.replace("Bool | u8;", "Bool | u8 | Unit;"),
        "missing match arm for union member Unit",
    );
}

#[test]
fn loop_progress_rechecks_a_branch_after_a_zero_step_edit() {
    let source = include_str!("programs/loop-progress.alu");
    compare_erased_names(
        source,
        &source.replace("end", "remaining"),
        &source.replace("i += 2;", "i += 0;"),
        "cannot prove loop progress on every back edge",
    );
}

#[test]
fn effect_transfer_rechecks_reordered_parameters_and_erases_the_alias() {
    let source = include_str!("programs/effect-transfer.alu");
    compare_erased_names(
        source,
        &source.replace("needs Save<Y, X>", "needs Alloc<Y>, Free<Y>, Free<X>"),
        &source.replace("Transfer<Source, Dest>", "Transfer<Dest, Source>"),
        "String.concat requires Alloc<Y>",
    );
}

#[test]
fn window_value_rechecks_callback_sources_and_erases_field_lifetimes() {
    let source = include_str!("programs/window-value.alu");
    compare_erased_names(
        source,
        &source.replace(
            "Window<'line, 'k>) -> &'line [u8]",
            "Window) -> Bytes from view.bytes",
        ),
        &source.replace("Window<'x, 'y>", "Window<'y, 'x>"),
        "callback `select` does not match",
    );
}

#[test]
fn storage_swap_rechecks_aliasing_and_erases_the_borrow_names() {
    let source = include_str!("programs/storage-swap.alu");
    let direct = source
        .replace(
            "    let left = &mut pair.first;\n    let right = &mut pair.second;\n",
            "\n\n",
        )
        .replace("left.*, &mut right.*", "pair.first, &mut pair.second");
    compare_erased_names(
        source,
        &direct,
        &source.replace("&mut right.*", "&mut pair.first"),
        "already borrowed",
    );
}

#[test]
fn callback_storage_renaming_erases_but_permissions_are_rechecked() {
    let src = include_str!("programs/callback-storage.alu");
    compare_erased_names(
        src,
        &src.replace("<T,", "<Local,").replace("<T>", "<Local>"),
        &src.replace("Alloc<A>, Free<A>, Stdout", "Free<A>, Stdout"),
        "grow requires Alloc<A>",
    );
}

#[test]
fn callback_owner_rechecks_transfer_and_release_on_edited_calls() {
    let src = include_str!("programs/callback-owner.alu");
    compare_erased_names(
        src,
        &src.replace("<S,", "<Heap,").replace("<S>", "<Heap>"),
        &src.replace("close(move text, pool);", ""),
        "without String.free",
    );
}

#[test]
fn resolution_diagnostics_preserve_first_declarations_and_recheck_all_signatures() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/resolution.alu");
    let duplicates = include_str!("programs/resolution-duplicates.alu");
    let invalid = include_str!("programs/resolution-errors.alu");
    fs::write(&file, good).unwrap();
    trace(home, &file);
    let rejected = |source: &str| rejected_edits(home, &file, source);
    let names = rejected(duplicates);
    assert_eq!(names.matches("first declaration").count(), 2);
    assert_eq!(names.matches("fn read(input: Bytes)").count(), 2);
    assert_eq!(names.matches("error: ").count(), 4);
    for line in 2..=5 {
        assert!(names.contains(&format!("source.alu:{line}:1")), "{names}");
    }
    let signatures = rejected(&format!("// shifted\n{invalid}"));
    let messages: Vec<_> = signatures
        .lines()
        .filter_map(|s| s.strip_prefix("error: "))
        .collect();
    assert_eq!(
        messages,
        [
            "unsupported type `Missing`",
            "unsupported type `Gone`",
            "unsupported effect `Mistake`",
            "Writer does not match Logger.print",
        ]
    );
    assert!(signatures.contains("source.alu:2:17"));
    assert!(signatures.contains("operation declared here"));
    fs::write(&file, good).unwrap();
    let result = invoke(home, &file, "run", &[]);
    assert_eq!(result, invoke(&home.join("clean"), &file, "run", &[]));
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn guarded_snapshot_is_rechecked_after_a_counter_reset() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/guarded-snapshot.alu");
    let bad = include_str!("programs/guarded-snapshot-reset.alu");
    for (source, status) in [(good, 0), (bad, 2), (good, 0)] {
        fs::write(&file, source).unwrap();
        let check = invoke(home, &file, "check", &[]);
        assert_eq!(check, invoke(&home.join("clean"), &file, "check", &[]));
        assert_eq!(check.status.code(), Some(status), "{check:?}");
        if status == 0 {
            assert_eq!(
                trace(home, &file).matches("reuse borrow(choose)").count(),
                1
            );
        } else {
            assert!(String::from_utf8_lossy(&check.stderr).contains("invalidate borrowed bytes"));
        }
    }
}

#[test]
fn scoped_io_rechecks_the_installed_handler_after_a_permission_edit() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/append-handle.alu");
    let bad = include_str!("programs/append-handle-policy.alu");
    for (source, status) in [(good, 0), (bad, 2), (good, 0)] {
        fs::write(&file, source).unwrap();
        let check = invoke(home, &file, "check", &[]);
        assert_eq!(check, invoke(&home.join("clean"), &file, "check", &[]));
        assert_eq!(check.status.code(), Some(status), "{check:?}");
        if status != 0 {
            assert!(
                String::from_utf8_lossy(&check.stderr)
                    .contains("LogOutput.write requires FsAppend<Logs>")
            );
            assert_eq!(check, invoke(home, &file, "run", &[]));
            assert_eq!(check, invoke(home, &file, "dump-c", &[]));
            let exe = home.join("out");
            assert_eq!(
                check,
                invoke(home, &file, "build", &["-o", exe.to_str().unwrap()])
            );
            assert!(!exe.exists());
        }
    }
}

#[test]
fn scoped_io_open_rechecks_the_pattern_and_close_on_source_edits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("program.alu");
    let good = include_str!("programs/open-handler.alu");
    let bad = good.replace("*/*.log", "security/*.log");
    let leak = include_str!("programs/open-leak.alu");
    for (index, (source, status)) in [(good, 0), (bad.as_str(), 2), (leak, 2), (good, 0)]
        .into_iter()
        .enumerate()
    {
        fs::write(&file, source).unwrap();
        let clean = dir.path().join(format!("clean{index}"));
        let check = invoke(dir.path(), &file, "check", &[]);
        assert_eq!(check.status.code(), Some(status), "{check:?}");
        assert_eq!(check, invoke(&clean, &file, "check", &[]));
        let c = invoke(dir.path(), &file, "dump-c", &[]);
        if status == 0 {
            assert_eq!(c, invoke(&clean, &file, "dump-c", &[]));
            assert!(c.status.success());
        } else {
            assert_eq!(check, c);
            assert_eq!(check, invoke(dir.path(), &file, "run", &[]));
            let exe = dir.path().join("out");
            assert_eq!(
                check,
                invoke(dir.path(), &file, "build", &["-o", exe.to_str().unwrap()])
            );
            assert!(!exe.exists());
        }
    }
}

#[test]
fn generic_directory_rechecks_the_rule_behind_a_forwarded_callback() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let good = include_str!("programs/open-callback.alu")
        .replace("openAppend(name)", r#"openAppend(b"api/today.log")"#);
    let bad = good.replace("*/*.log", "security/*.log");
    for (i, (source, status)) in [(&good, 0), (&bad, 2), (&good, 0)].into_iter().enumerate() {
        fs::write(&file, source).unwrap();
        let out = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert_eq!(
            out,
            invoke(&dir.path().join(format!("clean{i}")), &file, "dump-c", &[])
        );
        if status == 2 {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("path does not match Logs.pattern")
            );
        }
    }
}

#[test]
fn grant_identity_rechecks_a_second_binding_of_the_same_directory() {
    let src = include_str!("programs/grant-pair.alu");
    let renamed = src.replace("dir<A>", "dir<Other>");
    let invalid = src
        .replace(
            "let status: Int = match dir.",
            "let status: Int = with grant(logs) as other<B> { match other.",
        )
        .replace("                };", "                } };");
    compare_erased_names(
        src,
        &renamed,
        &invalid,
        "grant mismatch in appendPair: expected A, found B",
    );
}

#[test]
fn checked_open_rechecks_changed_pattern_guard_and_predicate_body() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let good = include_str!("programs/checked-open.alu");
    let missing = include_str!("programs/checked-open-missing.alu");
    let changed = good.replace(
        "struct Audit implements PathPolicy { const pattern: Bytes = b\"*/*.log\"",
        "struct Audit implements PathPolicy { const pattern: Bytes = b\"security/*.log\"",
    );
    let liar = good.replace("matchesPath(S.pattern, raw)", "true");
    for (i, (source, count)) in [
        (good, 1),
        (&changed, 2),
        (missing, 0),
        (&liar, 0),
        (good, 1),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&file, source).unwrap();
        let out = invoke(dir.path(), &file, "dump-c", &[]);
        assert_eq!(
            out,
            invoke(&dir.path().join(format!("clean{i}")), &file, "dump-c", &[])
        );
        if count == 0 {
            assert_eq!(out.status.code(), Some(2));
            assert_eq!(out, invoke(dir.path(), &file, "check", &[]));
        } else {
            assert!(out.status.success(), "{out:?}");
            assert_eq!(
                String::from_utf8(out.stdout)
                    .unwrap()
                    .matches(" = path_matches(")
                    .count(),
                count
            );
        }
    }
}

#[test]
fn tooling_defaults_reject_a_dead_write_before_execution_and_codegen() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("grep.alu");
    let exe = dir.path().join("grep");
    let warm = dir.path().join("warm");
    fs::write(&file, PILOT).unwrap();
    trace(&warm, &file);
    let hidden = PILOT.replace(
        "fn matches(line: Bytes, pattern: Bytes) -> Bool {",
        "fn debug(line: Bytes) -> Unit needs Output { discard Output.line(line); }
fn matches(line: Bytes, pattern: Bytes) -> Bool {
    if false { debug(line); }",
    );
    fs::write(&file, hidden).unwrap();
    let err = invoke(&warm, &file, "check", &[]);
    assert_eq!(err.status.code(), Some(2), "{err:?}");
    let text = String::from_utf8_lossy(&err.stderr);
    for label in [
        "debug requires Output",
        "matches does not declare Output",
        "debug declares its effects here",
        "if false { debug(line); }",
        "fn debug(line: Bytes) -> Unit needs Output",
    ] {
        assert!(text.contains(label), "{text}");
    }
    for (command, args) in [
        ("check", &[][..]),
        ("run", &["ark"]),
        ("build", &["-o", exe.to_str().unwrap()]),
        ("dump-c", &[]),
        ("dump-ir", &[]),
    ] {
        let clean = dir.path().join(command);
        for home in [&warm, &clean] {
            assert_eq!(invoke(home, &file, command, args), err);
            assert!(!exe.exists());
        }
    }
    fs::write(&file, PILOT).unwrap();
    assert!(trace(&warm, &file).contains("reuse arithmetic(matches)"));
    let ok = invoke(&warm, &file, "run", &["ark"]);
    assert!(ok.status.success(), "{ok:?}");
    assert_eq!(ok.stdout, b"bark\nark\n");
    assert!(ok.stderr.is_empty());
}

fn rejected_edits(home: &Path, file: &Path, source: &str) -> String {
    fs::write(file, source).unwrap();
    let check = invoke(home, file, "check", &[]);
    assert_eq!(check.status.code(), Some(2), "{check:?}");
    assert!(check.stdout.is_empty());
    assert_eq!(check, invoke(&home.join("clean"), file, "check", &[]));
    for verb in ["run", "dump-ir", "dump-c"] {
        assert_eq!(check, invoke(home, file, verb, &[]));
    }
    let exe = home.join("program");
    assert_eq!(
        check,
        invoke(home, file, "build", &["-o", exe.to_str().unwrap()])
    );
    assert!(!exe.exists());
    String::from_utf8(check.stderr).unwrap()
}

#[test]
fn resolution_diagnostics_report_independent_alias_errors_without_cascades() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/alias-diamond.alu");
    let types = include_str!("programs/alias-errors.alu");
    let effects = include_str!("programs/effect-alias-errors.alu");
    fs::write(&file, good).unwrap();
    let original = invoke(home, &file, "run", &[]);
    assert_eq!(original.stdout, b"ready\n");
    let check = |source: &str, expected: &[&str]| {
        let text = rejected_edits(home, &file, source);
        let messages: Vec<_> = text
            .lines()
            .filter_map(|s| s.strip_prefix("error: "))
            .collect();
        assert_eq!(messages, expected, "{text}");
        text
    };
    let type_errors = [
        "unsupported type `Missing`",
        "cyclic type alias through Other",
        "cyclic type alias through Loop",
        "unsupported type `BadLabel`",
        "unsupported type `BadOffset`",
        "unsupported type `Undefined`",
        "unknown alias parameter `typo`",
        "unknown predicate missing",
    ];
    let text = check(types, &type_errors);
    assert!(text.contains("Other depends on Pair"));
    check(&types.replace("Missing", "Bytes"), &type_errors[1..]);
    let effect_errors = [
        "unsupported effect `Unavailable`",
        "unsupported effect `Unknown`",
        "cyclic effect alias through ReadBack",
        "cyclic effect alias through SelfRef",
        "Plain requires no arguments",
    ];
    let text = check(effects, &effect_errors);
    assert!(text.contains("ReadBack depends on WriteBack"));
    check(
        &effects.replace("Unavailable, Unknown", "Stdout"),
        &effect_errors[2..],
    );
    let uses = check(
        include_str!("programs/alias-uses.alu"),
        &[
            "Write requires no arguments",
            "Grow requires one argument",
            "Grow requires one argument",
            "Write requires no arguments",
            "Grow requires one argument",
        ],
    );
    assert_eq!(uses.matches("effect alias declared here").count(), 5);
    fs::write(&file, good).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), original);
}

#[test]
fn checked_open_line_shifts_reuse_arithmetic_and_refresh_the_directory_label() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/checked-open.alu");
    let missing = include_str!("programs/checked-open-missing.alu");
    fs::write(&file, source).unwrap();
    assert!(trace(dir.path(), &file).contains("rerun arithmetic(main)"));
    fs::write(&file, format!("// shifted\n{source}")).unwrap();
    let shifted = trace(dir.path(), &file);
    assert!(shifted.contains("reuse arithmetic(main)"), "{shifted}");
    let out = invoke(dir.path(), &file, "dump-c", &[]);
    assert_eq!(out, invoke(&dir.path().join("clean"), &file, "dump-c", &[]));
    assert!(out.status.success());
    let errors = rejected_edits(dir.path(), &file, &format!("// shifted\n{missing}"));
    let line = missing
        .lines()
        .position(|s| s.contains("visit(next, raw)"))
        .unwrap()
        + 2;
    assert!(
        errors.contains(&format!("source.alu:{line}:35")),
        "{errors}"
    );
    assert!(errors.contains("this directory requires pathMatches<Audit>"));
}

#[test]
fn disk_cache_ignores_function_renumbering_but_preserves_call_equality() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    for (source, count) in [
        (PILOT, PILOT_PROOFS.len()),
        (include_str!("programs/observed-call.alu"), 1),
    ] {
        fs::write(&file, source).unwrap();
        assert_eq!(
            trace(home, &file).matches("rerun arithmetic").count(),
            count
        );
        let shifted = format!("fn unrelated() -> Bool {{ false }}\n{source}");
        fs::write(&file, &shifted).unwrap();
        let log = trace(home, &file);
        assert_eq!(log.matches("reuse arithmetic").count(), count, "{log}");
        let clean = tempfile::tempdir().unwrap();
        for cmd in ["run", "dump-c"] {
            let args: &[&str] = if cmd == "run" { &["ark"] } else { &[] };
            let cached = invoke(home, &file, cmd, args);
            assert!(cached.status.success(), "{cached:?}");
            assert_eq!(cached, invoke(clean.path(), &file, cmd, args));
        }
    }
    let wrong = include_str!("programs/observed-call-wrong.alu");
    let text = rejected_edits(home, &file, wrong);
    assert!(text.contains("requires result <= zero(n)"), "{text}");
    let other = wrong
        .replace("AtMost(zero(n))", "AtMost(ident(n))")
        .replace("    ident(n)\n", "    zero(n)\n");
    let text = rejected_edits(home, &file, &other);
    assert!(text.contains("requires result <= ident(n)"), "{text}");
}

#[test]
fn handoff_reports_the_file_owner_at_both_calls_and_unreachable_breaks() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let dead = include_str!("programs/handoff-file-dead.alu");
    let good = dead.replace("flag && !flag", "flag");
    fs::write(&file, &good).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
    let direct = format!("{}pump()\n}}", dead.split_once("loop {\n").unwrap().0);
    for (source, is_loop) in [(dead, true), (direct.as_str(), false)] {
        let text = rejected_edits(dir.path(), &file, source);
        assert!(
            text.contains("close or transfer the file before this permanent handoff"),
            "{text}"
        );
        assert_eq!(text.contains("cannot establish a reachable break"), is_loop);
        assert!(text.contains("owner acquired here"));
    }
    fs::write(&file, good).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
}

#[test]
fn disk_cache_reuses_only_the_current_borrow_conditions_and_byte_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let adjacent = include_str!("programs/adjacent-write.alu");
    let guarded = include_str!("programs/guarded-view.alu");
    let shifted = format!("// shift\n{adjacent}");
    fs::write(&file, adjacent).unwrap();
    let original = trace(home, &file);
    assert!(original.contains("borrow proof update"), "{original}");
    for src in [&shifted, &shifted.replace("b'X'", "b'Q'")] {
        fs::write(&file, src).unwrap();
        let log = trace(home, &file);
        assert!(log.contains("reuse borrow(update)"), "{log}");
        assert!(!log.contains("borrow proof "), "{log}");
        let result = invoke(home, &file, "run", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(result, invoke(clean.path(), &file, "run", &[]));
        assert!(result.status.success());
        assert_eq!(result.stdout.contains(&b'Q'), src.contains("b'Q'"));
    }
    for bad in [
        shifted.replace("data[2] =", "data[3] ="),
        shifted.replace("&middle[2..3]", "&middle[1..3]"),
        shifted.replace("&data[1..4]", "&data[0..4]"),
        shifted.replace("used <= index", "used <= data.len()"),
        shifted.replace("data[index] =", "let mut i = index; i = 0; data[i] ="),
    ] {
        let text = rejected_edits(home, &file, &bad);
        assert!(
            text.contains("cannot prove the byte ranges are disjoint"),
            "{text}"
        );
    }

    fs::write(&file, guarded).unwrap();
    assert!(trace(home, &file).contains("borrow proof choose"));
    assert!(trace(home, &file).contains("reuse borrow(choose)"));
    let bad = include_str!("programs/overlapping-guards.alu");
    let text = rejected_edits(home, &file, &format!("// shifted\n{bad}"));
    assert!(
        text.contains("source.alu:10:9") && text.contains("numeric guards overlap"),
        "{text}"
    );
    fs::write(&file, guarded).unwrap();
    assert!(trace(home, &file).contains("reuse borrow(choose)"));
}

#[test]
fn disk_cache_distinguishes_derived_offsets_with_the_same_operands() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let good = include_str!("programs/adjacent-derived.alu");
    let bad = include_str!("programs/adjacent-derived-wrong.alu");
    fs::write(&file, good).unwrap();
    let original = invoke(dir.path(), &file, "run", &[]);
    assert_eq!(original.stdout, b".\n..!.\n");
    assert!(trace(dir.path(), &file).contains("reuse borrow(update)"));
    let text = rejected_edits(dir.path(), &file, bad);
    assert!(text.contains("numeric guards overlap for i = 1"), "{text}");
    assert!(text.contains("borrow starts here"));
    fs::write(&file, good).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), original);
}

#[test]
fn info_exits_recheck_the_effect_identity_when_the_payload_and_code_stay_equal() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/info-exits.alu");
    let switched = source.replace("panic(PanicInfo(7))", "Raise.raise(PanicInfo(7))");
    for (src, code) in [(source, 1), (switched.as_str(), 2), (source, 1)] {
        fs::write(&file, src).unwrap();
        let warm = invoke(home, &file, "run", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(warm, invoke(clean.path(), &file, "run", &[]));
        assert_eq!(warm.status.code(), Some(code));
        assert!(warm.stderr.is_empty());
    }
    let missing = include_str!("programs/info-exits-missing.alu");
    for (src, required) in [
        (missing.to_owned(), "Catch<PanicInfo>"),
        (
            missing.replace("CatchPanic", "Catch<PanicInfo>"),
            "CatchPanic",
        ),
        (
            source.replace("Catch<PanicInfo>", "CatchPanic"),
            "Catch<PanicInfo>",
        ),
    ] {
        let text = rejected_edits(home, &file, &src);
        assert!(
            text.contains(&format!("requires {required} here")),
            "{text}"
        );
        assert!(text.contains("this effect can escape the call"));
    }
}

#[test]
fn handler_sibling_rechecks_the_active_capture_after_a_boundary_edit() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/handler-sibling.alu");
    let bad = include_str!("programs/handler-sibling-overlap.alu");
    fs::write(&file, good).unwrap();
    let run = invoke(home, &file, "run", &[]);
    assert_eq!(run.stdout, b".LR...\n");
    assert!(trace(home, &file).contains("reuse borrow(paint)"));
    let text = rejected_edits(home, &file, bad);
    for label in [
        "ranges are disjoint",
        "borrow starts here",
        "this use still needs the bytes",
    ] {
        assert!(text.contains(label), "{text}");
    }
    let swapped = good.replace(
        "fill(right) with Left(&mut left)",
        "fill(left) with Left(&mut right)",
    );
    fs::write(&file, swapped).unwrap();
    let new = invoke(home, &file, "run", &[]);
    assert_eq!(new.stdout, b".RL...\n");
    assert_eq!(new, invoke(&home.join("clean"), &file, "run", &[]));
}

#[test]
fn incremental_moves_report_the_current_sites_on_all_commands() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/struct-after-move.alu");
    let fixed = source.replace(
        "consume(move number)",
        "let saved = copy number; consume(move saved)",
    );
    fs::write(&file, &fixed).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
    let first = rejected_edits(dir.path(), &file, source);
    assert!(first.contains("source.alu:7:5") && first.contains("first moved here"));
    let shifted = format!(
        "// line\n{}",
        source.replace("number.value", "// shift\n    number.value")
    );
    let current = rejected_edits(dir.path(), &file, &shifted);
    assert!(
        current.contains("source.alu:9:5") && current.contains("first moved here"),
        "{current}"
    );
    fs::write(&file, fixed).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
}

#[test]
fn copy_argument_rechecks_the_source_move_and_the_last_use_of_the_returned_view() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/copy-argument.alu");
    fs::write(&file, source).unwrap();
    let run = invoke(dir.path(), &file, "run", &[]);
    assert_eq!(run.stdout, b"aa\naa\nba\n");
    for (bad, labels) in [
        (
            include_str!("programs/copy-argument-moved.alu").to_owned(),
            ["first moved here", "show(copy label)"],
        ),
        (
            include_str!("programs/copy-argument-stale.alu").to_owned(),
            ["borrow starts here", "this use still needs the bytes"],
        ),
        (
            source.replace(" implements Copy", ""),
            [
                "Label does not implement Copy",
                "move-only struct declared here",
            ],
        ),
        (
            source.replace("show(copy label)", "show(label)"),
            ["use move to transfer a struct", "show(label)"],
        ),
    ] {
        let text = rejected_edits(dir.path(), &file, &bad);
        for label in labels {
            assert!(text.contains(label), "{text}");
        }
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), run);
}

#[test]
fn nested_struct_edits_recheck_copy_permissions_bounds_and_view_lifetimes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/nested-struct.alu");
    fs::write(&file, source).unwrap();
    let run = invoke(dir.path(), &file, "run", &[]);
    assert_eq!(run.stdout, b"aa\naa\nba\n");
    for (bad, labels) in [
        (
            include_str!("programs/nested-struct-stale.alu").to_owned(),
            ["borrow starts here", "this use still needs the bytes"],
        ),
        (
            include_str!("programs/nested-struct-copy.alu").to_owned(),
            [
                "field `stamp` has move-only type Stamp",
                "move-only struct declared here",
            ],
        ),
        (
            source.replace("Label implements Copy", "Label"),
            [
                "field `label` has move-only type Label",
                "move-only struct declared here",
            ],
        ),
        (
            source.replace("count: 1", "count: 0"),
            ["required count bound", "count: 0"],
        ),
        (
            source.replace(
                "let rest = detach",
                "let lost = packet.stamp; let rest = detach",
            ),
            [
                "cannot copy field `stamp` implicitly",
                "let { stamp, ..rest } = move value",
            ],
        ),
        (
            source.replace(
                "let rest = detach",
                "let p = &packet.header; let lost = p.*; let rest = detach",
            ),
            [
                "cannot copy field `header` implicitly",
                "let { header, ..rest } = move value",
            ],
        ),
        (
            source.replace("if stamp.code", "let duplicate = move rest; if stamp.code"),
            ["use of a moved struct", "first moved here"],
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        for label in labels {
            assert!(diagnostic.contains(label), "{diagnostic}");
        }
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), run);
}

#[test]
fn nested_owner_edits_preserve_the_release_obligation_through_each_split() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/nested-owner.alu");
    fs::write(&file, source).unwrap();
    let run = invoke(dir.path(), &file, "run", &[]);
    assert_eq!(run.stdout, b"data\nlabel\n");
    for (bad, expected) in [
        (
            include_str!("programs/nested-owner-leak.alu").to_owned(),
            "releasing or transferring field `data` in Envelope without { tag }",
        ),
        (
            source.replace("write(move data, alloc);", ""),
            "releasing or transferring field `bytes` in Chunk",
        ),
        (
            source.replace("let { label, ..rest }", "let { label, .._ }"),
            "cannot abandon an owned remainder",
        ),
        (
            source.replace("defer Buffer.free(move bytes, alloc);", ""),
            "without Buffer.free",
        ),
        (
            source.replace(
                "struct Envelope<A> {",
                "struct Envelope<A> implements Copy {",
            ),
            "cannot implement Copy because `data` owns storage",
        ),
        (
            source.replace("data: Chunk<A>", "data: Chunk<Wrong>"),
            "Chunk requires one declared allocator identity",
        ),
        (
            source.replace("data: move chunk", "data: copy chunk"),
            "Chunk does not implement Copy",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), run);
}

#[test]
fn finish_record_edits_recheck_the_cleanup_owner_and_allocator() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/finish-record.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &["fail"]);
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(result.stdout, b"sent\n");
    let stale = source
        .replace(
            "let code: Int",
            r#"let view = match &result {
        Err(FinishError.Cleanup(p, _)) => p.data.bytes(),
        Ok(_) => b"",
        Err(_) => b"",
    };
    let code: Int"#,
        )
        .replace("if !valid", "discard Stdout.line(view); if !valid");
    for (bad, expected) in [
        (
            include_str!("programs/finish-record-lost.alu").to_owned(),
            "cannot discard the cleanup owner",
        ),
        (
            include_str!("programs/finish-record-wrong.alu").to_owned(),
            "the destination must preserve the work allocator",
        ),
        (
            source.replace("FinishError<Package<A>", "FinishError<Buffer<A>"),
            "must match the work type and allocator identity",
        ),
        (
            source.replace("match &mut result", "match &result"),
            "requires a mutable binding",
        ),
        (stale, "this use still needs the bytes"),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &["fail"]), result);
}

#[test]
fn to_int_rechecks_the_guard_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let guarded = "fn code(status: usize) -> Int { if status <= 255 { toInt(status) } else { 2 } }";
    fs::write(&file, guarded).unwrap();
    assert!(trace(home, &file).contains("rerun arithmetic(code)"));
    let diagnostic = rejected_edits(
        home,
        &file,
        "fn code(status: usize) -> Int { toInt(status) }",
    );
    assert!(diagnostic.contains("fits Int"), "{diagnostic}");
    fs::write(&file, guarded).unwrap();
    assert!(trace(home, &file).contains("reuse arithmetic(code)"));
}

#[test]
fn to_int_rechecks_the_int_limit_when_switching_targets() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let native: &[&str] = &[];
    let wasm = &["--target", "wasm32-wasip2"];
    for (value, args, fits) in [
        ("9223372036854775807", native, true),
        ("9223372036854775808", native, false),
        ("2147483647", wasm, true),
        ("2147483648", native, true),
        ("2147483648", wasm, false),
        ("2147483648", native, true),
    ] {
        fs::write(&file, format!("fn code() -> Int {{ toInt({value}) }}")).unwrap();
        let out = invoke(home, &file, "check", args);
        assert_eq!(out.status.success(), fits, "{value} {args:?} {out:?}");
        if !fits {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("fits Int"),
                "{out:?}"
            );
        }
    }
}

#[test]
fn fixed_width_rechecks_arithmetic_when_only_the_width_changes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let narrow = include_str!("programs/fixed-width-overflow.alu");
    let wide = narrow.replace("u32", "u64");
    fs::write(&file, &wide).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
    assert!(trace(dir.path(), &file).contains("reuse arithmetic(increment)"));
    for (bad, reason) in [
        (narrow, "cannot prove the sum fits u32"),
        (
            include_str!("programs/fixed-width-mixed.alu"),
            "expected u64, found usize",
        ),
        ("fn n() -> u32 { 4294967296 }", "literal does not fit u32"),
        (
            "fn n() -> u32 { 4294967296u32 }",
            "literal does not fit u32",
        ),
        (
            "fn n() -> u64 { 18446744073709551616u64 }",
            "literal does not fit u64",
        ),
        (
            "fn n() -> u64 { 18446744073709551615 + 1 }",
            "cannot prove the sum fits u64",
        ),
    ] {
        let text = rejected_edits(dir.path(), &file, bad);
        assert!(text.contains(reason), "{text}");
    }
    fs::write(&file, &wide).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
}

#[test]
fn fixed_add_rechecks_wrapping_proofs_and_propagation() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let original = "
        type Zero = { n: u32 | n == 0 };
        fn wrapped() -> Zero { wrappingAdd(4294967295, 1) }
        fn next(n: u32) -> Result<u32, Overflow> {
            discard checkedAdd(n, 1)?;
            Ok(n + 1)
        }";
    fs::write(&file, original).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
    assert!(trace(dir.path(), &file).contains("reuse arithmetic(wrapped)"));
    for (bad, expected) in [
        (original.replace("u32", "u64"), "required count bound"),
        (original.replace("1)?;", "1);"), "sum fits u32"),
        (
            original.replace("checkedAdd(n, 1)", "checkedAdd(n, 0)"),
            "sum fits u32",
        ),
        (
            original.replace("checkedAdd(n, 1)", "checkedAdd(n, 1u64)"),
            "expected u32, found u64",
        ),
        (
            include_str!("programs/fixed-add-unchecked.alu").to_owned(),
            "sum fits u32",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, original).unwrap();
    assert!(invoke(dir.path(), &file, "check", &[]).status.success());
}

#[test]
fn float_union_rechecks_members_operands_and_literal_range() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/float-union.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    for (bad, expected) in [
        (
            include_str!("programs/float-union-missing.alu").to_owned(),
            "missing match arm for union member Float",
        ),
        (
            source.replace("n - 16777216.0", "n - 16777216"),
            "expected Float, found usize",
        ),
        (
            source.replace("1.0e-307", "1.0e400"),
            "expected a finite Float literal",
        ),
        (
            source.replace("1.0e-307", "1e-"),
            "expected a finite Float literal",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn scalar_union_width_rechecks_a_narrower_alias() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("width.alu");
    let source = include_str!("programs/union-width.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    let diagnostic = rejected_edits(
        dir.path(),
        &file,
        include_str!("programs/union-width-narrow.alu"),
    );
    assert!(
        diagnostic.contains("expected Bool | u8, found Bool | u8 | u32"),
        "{diagnostic}"
    );
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn subtract_assign_rechecks_guards_and_counter_progress_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/subtract-assign.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    let underflow = "cannot prove the subtraction stays nonnegative";
    let progress = "cannot prove loop progress";
    for (bad, expected) in [
        (
            include_str!("programs/subtract-assign-underflow.alu").to_owned(),
            underflow,
        ),
        (
            include_str!("programs/subtract-assign-stalled.alu").to_owned(),
            progress,
        ),
        (
            source.replace("n -= 1; }\n    if n", "n -= 1; n += 1; }\n    if n"),
            progress,
        ),
        (source.replace("i -= 1;", "i -= 2;"), underflow),
        (
            source.replace("self.left < price", "self.left == price"),
            underflow,
        ),
        (source.replace("left.* -= 1", "left.* -= 2"), underflow),
        (
            source.replace("let mut big", "let big"),
            "immutable binding",
        ),
        (
            source.replace("n -= 1; }\n    if n", "n -= 1u64; }\n    if n"),
            "expected u32, found u64",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn payload_enum_rechecks_the_declared_record_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("step.alu");
    let source = include_str!("programs/issue-step.alu");
    fs::write(&file, source).unwrap();
    let original = invoke(home, &file, "run", &[]);
    assert!(original.status.success(), "{original:?}");

    let other = source.lines().next().unwrap().replace("Issue", "Other");
    let changed = format!(
        "{other}\n{}",
        source.replace("Record(Issue)", "Record(Other)")
    );
    let error = rejected_edits(home, &file, &changed);
    assert!(
        error.contains("expected Other, found Issue") && error.contains("step.alu:8:"),
        "{error}"
    );

    fs::write(&file, changed.replace("issue = Issue", "issue = Other")).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), original);
}

#[test]
fn scalar_error_rechecks_the_payload_and_destination_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/parse-offset.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert_eq!(result.stdout, b"111\n");
    for (bad, expected) in [
        (
            include_str!("programs/parse-offset-missing.alu").to_owned(),
            "cannot propagate ParseError here",
        ),
        (
            source.replace("Invalid(usize)", "Invalid(u32)"),
            "expected u32, found usize",
        ),
        (
            source.replace("Invalid(i)", "Invalid"),
            "requires a payload of type usize",
        ),
        (source.replace("Invalid(at)", "Invalid"), "bind the payload"),
        (
            source.replace("at == expected", "raw[at] == b'x'"),
            "cannot prove the byte index",
        ),
        (
            source.replace("Invalid(i)", "Invalid(i, i)"),
            "expects 1 payload",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn union_result_rechecks_the_success_union_and_the_moved_result() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/union-result.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    for (bad, expected) in [
        (
            include_str!("programs/union-result-narrow.alu").to_owned(),
            "expected Bool | u8, found Bool | u8 | u32",
        ),
        (
            source.replace("Token | u32 | Float", "Token | u32 | Float | Unit"),
            "missing match arm for union member Unit",
        ),
        (
            source.replace("match &result", "match move result"),
            "use of a moved result",
        ),
        (
            source.replace("read(choice).mapErr(Issue.Read)?", "read(choice)?"),
            "cannot propagate ReadError",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn union_result_nested_rechecks_pair_members_and_catch_results() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/union-result-nested.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    for (bad, expected) in [
        (
            include_str!("programs/union-result-nested-wrong.alu").to_owned(),
            "expected Result<u8, BoundsError>, found Result<Bool | u8, BoundsError>",
        ),
        (
            source.replace("Float | u64", "Float | u64 | u32"),
            "missing match arm for union member u32",
        ),
        (
            source.replace(
                "Result<Result<Token, PanicInfo>",
                "Result<Result<u8, PanicInfo>",
            ),
            "expected Result<Result<u8, PanicInfo>",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn finish_union_rechecks_the_recovered_work_type_and_field_tag() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/finish-union.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    let alias = source.replace("FinishError<Token,", "FinishError<u64 | Float | u8 | Bool,");
    fs::write(&file, alias).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
    for (bad, expected) in [
        (
            include_str!("programs/finish-union-wrong.alu").to_owned(),
            "cannot propagate FinishError<Bool | u8, ReadError, PanicInfo>",
        ),
        (
            source.replace("Retry(Token)", "Retry(Bool)"),
            "expected Bool, found Bool | u8 | u64 | Float",
        ),
        (
            source.replace("Cleanup(v, e)", "Cleanup(v)"),
            "expects 2 payload bindings",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn error_group_rechecks_alias_members_and_forwarding() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/error-group.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    for (bad, expected) in [
        (
            include_str!("programs/error-group-outside.alu").to_owned(),
            "WriteError is outside the error union",
        ),
        (
            source.replace("Err(e: Input)", "Err(e: Issue)"),
            "missing match arm for Err(error: Utf8Error)",
        ),
        (
            source
                .replace("Err(e: Input)", "Err(e: Problem)")
                .replace("Err(_: WriteError) => Ok(false),", ""),
            "cannot return WriteError",
        ),
        (
            source.replace(
                "Err(e) => Err(move e)",
                "Err(_) => Ok(true), Err(e) => Err(move e)",
            ),
            "unreachable or invalid Result pattern",
        ),
        (
            source.replace(
                "match decode(mode) {",
                "let result = decode(mode); match &result {",
            ),
            "cannot return a borrowed error by value",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn finish_error_unions_recheck_work_cleanup_and_wrapper_types() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.alu");
    let source = include_str!("programs/finish-error-unions.alu");
    fs::write(&file, source).unwrap();
    let result = invoke(dir.path(), &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    let alias = source.replace(
        "Trouble, Trouble>",
        "PanicInfo | Utf8Error | CloseError, Trouble>",
    );
    fs::write(&file, alias).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
    for (bad, expected) in [
        (
            include_str!("programs/finish-error-unions-narrow.alu").to_owned(),
            "cannot propagate FinishError<usize, ReadError | WriteError",
        ),
        (
            source.replace("Inner(Trouble)", "Inner(PanicInfo | Utf8Error)"),
            "Wrapped.Inner expects Utf8Error | PanicInfo, found Utf8Error | PanicInfo | CloseError",
        ),
        (
            source.replace("Trouble, Trouble>", "Trouble, PanicInfo>"),
            "expected Result<usize, FinishError",
        ),
        (
            source.replace(
                "CloseError { Busy, Denied }",
                "CloseError { Busy, Denied, Code(usize, PanicInfo) }",
            ),
            "cannot nest CloseError",
        ),
    ] {
        let diagnostic = rejected_edits(dir.path(), &file, &bad);
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(dir.path(), &file, "run", &[]), result);
}

#[test]
fn source_sites_keep_the_guard_and_shift_the_read_after_a_cached_proof() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/guarded-byte.alu");
    fs::write(&file, source).unwrap();
    assert!(trace(home, &file).contains("rerun arithmetic(byteOrZero)"));
    fs::write(
        &file,
        source.replace("return bytes", "// guarded\n        return bytes"),
    )
    .unwrap();
    assert!(trace(home, &file).contains("reuse arithmetic(byteOrZero)"));
    for (command, guard, read) in [
        ("dump-ir", "  @2:8", "  @4:16"),
        ("dump-c", "// line 2", "// line 4"),
    ] {
        let warm = invoke(home, &file, command, &[]);
        assert!(warm.status.success());
        assert_eq!(warm, invoke(&home.join(command), &file, command, &[]));
        let code = String::from_utf8(warm.stdout).unwrap();
        assert!(
            code.lines()
                .any(|l| l.contains("v1 < v2") && l.ends_with(guard)),
            "{code}"
        );
        assert!(
            code.lines()
                .any(|l| l.contains("[v1]") && l.ends_with(read)),
            "{code}"
        );
    }
}

#[test]
fn selected_field_preserves_permissions_and_checks_every_origin() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/selected-field.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let conflict = rejected_edits(
        home,
        &file,
        include_str!("programs/selected-field-conflict.alu"),
    );
    for label in [
        "conflicting borrow of field `left`",
        "borrow starts here",
        "this use still needs the borrow",
    ] {
        assert!(conflict.contains(label), "{conflict}");
    }
    let method = include_str!("programs/selected-field-method.alu");
    for (bad, reason) in [
        (
            source.replace("row.right = b'Y'", "row.left = b'Y'"),
            "conflicting borrow of field `left`",
        ),
        (
            source.replace("p.* = b'X';", "let old = row.left; p.* = old;"),
            "conflicting borrow of field `left`",
        ),
        (
            source.replace("data[2] = q.*", "q.* = data[2]"),
            "cannot write through a shared field reference",
        ),
        (
            source.replace("&mut row.right", "&row.right"),
            "if branches must produce the same type",
        ),
        (
            method.replace("&mut right }", "&right }"),
            "writing `right` requires",
        ),
        (
            method.replace("p.* = 17", "p.* += 1"),
            "cannot prove the sum fits usize",
        ),
        (
            include_str!("programs/selected-field-escape.alu").to_owned(),
            "borrowed field would outlive the struct",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &bad);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn selected_field_forgets_bounds_only_for_possible_targets() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/selected-field-bound.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for field in ["left", "right"] {
        let bad = source.replace("data[row.safe]", &format!("data[row.{field}]"));
        let error = rejected_edits(home, &file, &bad);
        assert!(error.contains("cannot prove the byte index"), "{error}");
    }
    let refined = include_str!("programs/selected-field-refined.alu");
    fs::write(&file, refined).unwrap();
    trace(home, &file);
    for (value, label) in [
        (0, "Positive requires right > 0"),
        (4, "Small requires left < 4"),
    ] {
        let bad = refined.replace("p.* += 1", &format!("p.* = {value}"));
        let error = rejected_edits(home, &file, &bad);
        assert!(
            error.contains("cannot prove the required count bound") && error.contains(label),
            "{error}"
        );
    }
}

#[test]
fn mutual_tail_checks_each_edge_and_rejects_pending_work_after_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/mutual-tail.alu");
    fs::write(&file, source).unwrap();
    let first = trace(home, &file);
    assert!(
        first.contains("rerun arithmetic(ping)") && first.contains("rerun arithmetic(pong)"),
        "{first}"
    );
    let ir = invoke(home, &file, "dump-ir", &[]);
    assert_eq!(
        String::from_utf8(ir.stdout)
            .unwrap()
            .matches("tail call ")
            .count(),
        2
    );
    for edge in ["ping", "pong"] {
        let same = source.replace(&format!("{edge}(n - 1"), &format!("{edge}(n"));
        fs::write(&file, &same).unwrap();
        trace(home, &file);
        assert_eq!(
            invoke(home, &file, "dump-c", &[]),
            invoke(&home.join("clean"), &file, "dump-c", &[])
        );
        let reset = source.replace(&format!("{edge}(n - 1"), &format!("{edge}(7"));
        let error = rejected_edits(home, &file, &reset);
        assert!(
            error.contains("recursive calls decrease") && error.contains(&format!("{edge}(7,")),
            "{error}"
        );
    }
    let stalled = rejected_edits(
        home,
        &file,
        include_str!("programs/mutual-tail-stalled.alu"),
    );
    assert_eq!(stalled.matches("recursive calls decrease").count(), 2);
    let pending = source.replace("pong(n - 1", "!pong(n - 1");
    assert!(rejected_edits(home, &file, &pending).contains("outside tail position"));
    fs::write(&file, format!("// shift\n{source}")).unwrap();
    let restored = trace(home, &file);
    assert!(
        restored.contains("reuse arithmetic(ping)") && restored.contains("reuse arithmetic(pong)"),
        "{restored}"
    );
    assert_eq!(
        invoke(home, &file, "dump-c", &[]),
        invoke(&home.join("restored"), &file, "dump-c", &[])
    );
}

#[test]
fn joined_bound_rechecks_every_path_before_reusing_a_concrete_answer() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/joined-bound.alu");
    fs::write(&file, source).unwrap();
    let initial = trace(home, &file);
    assert_eq!(initial.matches("evaluate bound room = 3").count(), 3);
    for bad in [
        source.replace("else { 5 - 1 }", "else { 1 }"),
        source.replace("first { 3 + 1 }", "first { 1 }"),
        source.replace("wxyz", "wx"),
        source.replace("abcd", "a"),
        source.replace("n - 1", "0"),
        include_str!("programs/joined-bound-stale.alu").to_owned(),
        include_str!("programs/joined-bound-handler.alu").to_owned(),
    ] {
        let error = rejected_edits(home, &file, &bad);
        assert!(
            error.contains("cannot prove the required count bound"),
            "{error}"
        );
    }
    fs::write(&file, format!("// shifted\n{source}")).unwrap();
    let restored = trace(home, &file);
    assert!(restored.contains("reuse arithmetic(main)"), "{restored}");
    assert_eq!(restored.matches("evaluate bound room = 3").count(), 3);
    let code = invoke(home, &file, "dump-c", &[]);
    assert!(code.status.success());
    assert!(!String::from_utf8(code.stdout).unwrap().contains("room"));
}

#[test]
fn guard_width_rechecks_parameter_snapshot_and_success_after_widening() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/guard-width.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let warm = trace(home, &file);
    for function in ["choose", "saved", "add", "byte", "wide"] {
        assert!(
            warm.contains(&format!("reuse borrow({function})")),
            "{warm}"
        );
    }
    for (from, to, guard) in [
        ("x: u32, y: u32", "x: u64, y: u64", "x > 4294967295"),
        ("limit() -> u32", "limit() -> u64", "index > 4294967295"),
        ("add(x: u32)", "add(x: u64)", "count > 4294967295"),
        ("if ch <", "if ch <=", "guard is true"),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(
            diagnostic.contains("invalidate borrowed bytes") && diagnostic.contains(guard),
            "{diagnostic}"
        );
    }
    let overlap = rejected_edits(
        home,
        &file,
        include_str!("programs/guard-width-overlap.alu"),
    );
    assert!(overlap.contains("count = 4294967296"), "{overlap}");
}

#[test]
fn slice_results_recheck_named_ranges_and_forwarded_promises() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/split-result-named.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse borrow(halves)"));
    for (from, to, reason) in [
        ("buffer[mid..n]", "buffer[0..n]", "ranges are disjoint"),
        ("(b, a)", "(a, b)", "count bound"),
        (
            "halves(&mut data, mid)",
            "halves(&mut data, 0)",
            "count bound",
        ),
        (
            "{ left: &mut [u8] | left.len() == mid }",
            "&mut [u8]",
            "count bound",
        ),
        (
            "{ second: &mut [u8] | second.len() == mid }",
            "&mut [u8]",
            "head[1]",
        ),
        ("bytes[5]", "bytes[1]", "invalidate borrowed bytes"),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn nested_cause_rechecks_the_payload_after_alias_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/nested-cause.alu");
    fs::write(&file, source).unwrap();
    let valid = invoke(home, &file, "run", &[]);
    assert!(valid.status.success(), "{valid:?}");
    for (from, to, expected) in [
        ("At(usize)", "At(usize, ReadError)", "cannot nest Issue"),
        ("Bad(Token)", "Bad(Wrapped)", "cannot nest"),
        (
            "Wrapped.Inner(Issue.Bad(1u8))",
            "Wrapped.Inner(Issue.At(false))",
            "expected usize",
        ),
        (
            "Inner(Problem)",
            "Inner(Utf8Error)",
            "Wrapped.Inner expects Utf8Error",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    for source in [
        include_str!("programs/nested-cause-recursive.alu"),
        "type Combined = FinishError<usize, Issue, ReadError>; enum Issue { Bad(ReadError) }",
    ] {
        let diagnostic = rejected_edits(home, &file, source);
        assert!(diagnostic.contains("cannot nest"), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), valid);
}

#[test]
fn let_else_rechecks_failure_before_reusing_a_successful_binding() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/text-search.alu");
    let (before, body) = source.split_once("discard match move result").unwrap();
    let (_, after) = body.split_once("};").unwrap();
    let binding = format!(
        r#"{before}let Some(text) = move result else {{
        discard Stdout.line(b"-");
        return ();
    }};
    discard Stdout.line(bytes(text));{after}"#
    );
    fs::write(&file, source).unwrap();
    let expected = invoke(home, &file, "run", &[]);
    assert!(expected.status.success(), "{expected:?}");
    fs::write(&file, &binding).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), expected);
    let diagnostic = rejected_edits(home, &file, &binding.replace("return ();", "()"));
    assert!(diagnostic.contains("must diverge"), "{diagnostic}");
    fs::write(&file, &binding).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), expected);
}

#[test]
fn let_else_keeps_read_bounds_and_evaluates_each_reader_once() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let (reader, _) = include_str!("programs/trait-count.alu")
        .split_once("fn main()")
        .unwrap();
    let reader = reader
        .replace("impl Reader<{}>", "impl Reader<{Stdout}>")
        .replace("}, Fault> {", "}, Fault> needs Stdout {")
        .replace("if !self.live", "discard Stdout.line(cmd); if !self.live");
    for bindings in [
        "let a = match forward(&mut port, &mut data) { Ok(n) => n, Err(_) => { return 1; }, };
         let b = match direct(&mut port, &mut data[1..3]) { Ok(n) => n, Err(_) => { return 2; }, };",
        "let Ok(a) = forward(&mut port, &mut data) else { return 1; };
         let Ok(b): Result<usize, Fault> = direct(&mut port, &mut data[1..3]) else { return 2; };",
    ] {
        let program = format!(
            r#"use std::io::*;
{reader}
fn main(args: &[Bytes]) -> Int needs Stdout {{
    let mut port = Port {{ live: args.len() == 1 }};
    let mut data = [0u8; 3];
    {bindings}
    discard &data[0..a];
    discard &data[1..1+b];
    if a != 3 || b != 2 {{ return 3; }}
    0
}}"#
        );
        fs::write(&file, program).unwrap();
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let exe = {
            let path = home.join("native");
            let build = invoke(home, &file, "build", &["-o", path.to_str().unwrap()]);
            assert!(build.status.success(), "{build:?}");
            path
        };
        for (args, code, output) in [
            (&[][..], 0, &b"query\nquery\n"[..]),
            (&["offline"][..], 1, &b"query\n"[..]),
        ] {
            let run = invoke(home, &file, "run", args);
            assert_eq!(run.status.code(), Some(code), "{run:?}");
            assert_eq!(run.stdout, output);
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            assert_eq!(Command::new(&exe).args(args).output().unwrap(), run);
        }
    }
}

#[test]
fn match_block_rechecks_arm_scopes_loan_exits_and_tail_types() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/match-block.alu");
    fs::write(&file, source).unwrap();
    let valid = invoke(home, &file, "run", &[]);
    assert_eq!(valid.stdout, b"sent\nsent\n");
    for (from, to, reason) in [
        (
            "defer Buffer.free(move data, alloc);",
            "",
            "release the buffer on every path",
        ),
        ("let code: Int = 2; code", "code", "unknown variable `code`"),
        (
            "let code: Int = 2; code",
            "true",
            "match arms must produce the same type",
        ),
        (
            "let line = data.bytes();",
            "let data = data.bytes();",
            "shadowing",
        ),
        ("Stdout.line(line)?;", "Stdout.line(line);", "unused Result"),
        (
            "Err(e) => { return Err(move e);",
            "Err(e) => { return Err(move e); discard true;",
            "unreachable",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    let diagnostic = rejected_edits(home, &file, include_str!("programs/match-block-escape.alu"));
    assert!(diagnostic.contains("outlive the array"), "{diagnostic}");
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), valid);
}

#[test]
fn match_cause_keeps_nested_patterns_exhaustive_across_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/match-cause.alu");
    fs::write(&file, source).unwrap();
    let valid = invoke(home, &file, "run", &[]);
    assert!(valid.status.success(), "{valid:?}");
    for (from, to, reason) in [
        (
            "Issue.Empty => i == 2,",
            "",
            "missing match arm for Issue.Empty",
        ),
        (
            "At(usize)",
            "At(usize), Lost(Bool)",
            "missing match arm for Issue.Lost(_)",
        ),
        ("Issue.At(offset)", "Issue.At", "bind the payload"),
        (
            "match &problem",
            "match move problem",
            "cannot move a borrowed error",
        ),
        (
            "match move problem",
            "match problem",
            "inspect the error with",
        ),
        (
            "Issue.At(n)",
            "Err(Issue.At(n))",
            "match the error directly",
        ),
        ("_: Utf8Error", "_: WriteError", "outside the error union"),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    let moved = include_str!("programs/match-cause-moved.alu");
    for last in [
        "match &e { Issue.Empty => seen }",
        "match move e { Issue.Empty => seen }",
        "-> Bool { let r: Result<Unit, Issue> = Err(move e); discard move r; seen }",
    ] {
        let diagnostic = rejected_edits(
            home,
            &file,
            &moved.replace("match &e { Issue.Empty => seen }", last),
        );
        assert!(
            diagnostic.contains("use of a moved error") && diagnostic.contains("first moved here"),
            "{diagnostic}"
        );
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), valid);
}

#[test]
fn ok_member_checks_alias_members_and_reachability_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/ok-member.alu");
    fs::write(&file, source).unwrap();
    let original = invoke(home, &file, "run", &[]);
    assert!(original.status.success(), "{original:?}");
    let missing = include_str!("programs/ok-member-missing.alu");
    assert!(rejected_edits(home, &file, missing).contains("missing match arm for Ok(_: Float)"));
    for (from, to, reason) in [
        ("Ok(n: Count)", "Ok(n: Int)", "unreachable"),
        (
            "Ok(value: Small)",
            "Ok(_) => false, Ok(value: Small)",
            "unreachable",
        ),
        (
            "Ok(value: Wide)",
            "Ok(_: Flag) => false, Ok(value: Wide)",
            "unreachable",
        ),
        ("flag: Flag", "_: Small => false, flag: Flag", "unreachable"),
        ("flag: Flag", "flag: Wide", "invalid union member Wide"),
        ("Ok(n: Count)", "Ok(n: Bytes)", "invalid union member Bytes"),
        (
            "match &result",
            "match move result",
            "use of a moved result",
        ),
    ] {
        let edited = source.replace(from, to);
        let message = rejected_edits(home, &file, &edited);
        assert!(message.contains(reason), "{message}");
    }
    let stale = "type Flag = Bool | u8; fn read(f: Flag) -> Bool {
        let saved = move f; match &f { _: Flag => true }
    }";
    assert!(rejected_edits(home, &file, stale).contains("use of a moved union"));
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), original);
}

#[test]
fn error_move_rechecks_reads_after_transfers_and_names_the_binding() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/error-move.alu");
    fs::write(&file, source).unwrap();
    let original = invoke(home, &file, "run", &[]);
    assert!(original.status.success(), "{original:?}");
    let transfer = include_str!("programs/error-move-implicit.alu");
    let implicit = rejected_edits(home, &file, transfer);
    assert!(
        implicit.contains("transfer the error with `move e`"),
        "{implicit}"
    );
    for code in [
        include_str!("programs/error-move-twice.alu").to_owned(),
        source.replace(
            "let saved = move e;",
            "let saved = move e; discard e.offset();",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &code);
        assert!(
            diagnostic.contains("use of a moved error") && diagnostic.contains("first moved here"),
            "{diagnostic}"
        );
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), original);
}

#[test]
fn file_borrow_rechecks_permission_and_close_on_an_edited_arm() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/file-borrow.alu");
    fs::write(&file, source).unwrap();
    let good = invoke(home, &file, "dump-c", &[]);
    assert!(good.status.success(), "{good:?}");
    for (code, reason) in [
        (
            source.replace("match &mut opened", "match &opened"),
            "cannot append through a shared file",
        ),
        (
            source.replace("FsAppend<Logs>, ", ""),
            "save requires FsAppend<Logs>",
        ),
        (
            source
                .replace("AppendFile.close(move owner)", "Ok(())")
                .replace("let closed =", "let closed: Result<Unit, CloseError> ="),
            "AppendFile.close",
        ),
        (
            include_str!("programs/file-borrow-close.alu").to_owned(),
            "AppendFile.close requires an owned file",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &code);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "dump-c", &[]), good);
    assert_eq!(invoke(&home.join("fresh"), &file, "dump-c", &[]), good);
}

#[test]
fn file_record_rechecks_scope_and_ownership_after_field_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/file-record-grant.alu");
    fs::write(&file, source).unwrap();
    let good = invoke(home, &file, "dump-c", &[]);
    assert!(good.status.success(), "{good:?}");
    for (code, reason) in [
        (
            include_str!("programs/file-record-leak.alu").to_owned(),
            "wildcard cannot abandon",
        ),
        (
            include_str!("programs/file-record-mixed.alu").to_owned(),
            "expected Session<Audit>, found Session<Logs>",
        ),
        (
            source.replace(
                "pack<P, G>(file: AppendFile<P, G>) -> Session<P, G>",
                "pack<P>(file: AppendFile<P>) -> Session<P>",
            ),
            "Session expects a policy and a grant",
        ),
        (source.replace("FsAppend<T, G>, ", ""), "requires FsAppend"),
        (
            source.replace("let { count, ..rest }", "let { count, .._ }"),
            "wildcard cannot abandon",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &code);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    let renamed = source.replace("logs<A>", "logs<B>");
    fs::write(&file, renamed).unwrap();
    assert_eq!(invoke(home, &file, "dump-c", &[]), good);
    assert_eq!(invoke(&home.join("fresh"), &file, "dump-c", &[]), good);
}

#[test]
fn typed_initializer_rechecks_branch_values_bounds_and_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/typed-initializer.alu");
    fs::write(&file, source).unwrap();
    let good = invoke(home, &file, "run", &["send"]);
    assert_eq!(good.stdout, b"sent\n");
    for (from, to, reason) in [
        (
            "if valid { 3 }",
            "if valid { 4 }",
            "cannot prove the required count bound",
        ),
        ("4294967295", "4294967296", "literal does not fit u32"),
        (
            "defer Buffer.free(move data, alloc);",
            "",
            "without Buffer.free",
        ),
        ("if first { -0.5 }", "if first { false }", "found Bool"),
        (
            "else { Ok(()) }",
            "else { () }",
            "expected Result<Unit, WriteError>, found Unit",
        ),
        (
            "if first { prepare(alloc)? }",
            "if false { prepare(alloc) }",
            "expected Buffer",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    let wrong = include_str!("programs/typed-initializer-wrong.alu");
    let diagnostic = rejected_edits(home, &file, wrong);
    assert!(diagnostic.contains("expected Result<u32, Overflow>, found Bool"));
    assert!(diagnostic.contains("5:9"), "{diagnostic}");
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "run", &["send"]), good);
    assert_eq!(invoke(&home.join("fresh"), &file, "run", &["send"]), good);
}

#[test]
fn finish_file_rechecks_the_cleanup_arms_and_grant() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/finish-file.alu");
    fs::write(&file, source).unwrap();
    let good = invoke(home, &file, "dump-c", &[]);
    assert!(good.status.success(), "{good:?}");
    let cleanup = "Err(FinishError.Cleanup(owner, _)) => close(move owner, move written)";
    for (from, to, reason) in [
        (
            cleanup,
            "Err(FinishError.Cleanup(_, _)) => 1",
            "cannot discard the cleanup owner",
        ),
        (
            cleanup,
            "Err(FinishError.Cleanup(owner, _)) => 1",
            "file ownership differs across paths",
        ),
        (
            "FinishError<AppendFile<S, G>",
            "FinishError<AppendFile<S>",
            "must match the work file type, policy and grant",
        ),
        (
            "match &mut result",
            "match &result",
            "cannot append through a shared file",
        ),
        (
            "Err(FinishError.Cleanup(writer, _)) => writer.append(data)",
            "Err(FinishError.Cleanup(writer, _)) => AppendFile.close(move writer)",
            "AppendFile.close requires an owned file",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    let diagnostic = rejected_edits(home, &file, include_str!("programs/finish-file-grant.alu"));
    assert!(
        diagnostic
            .contains("cannot propagate a cleanup owner to a different file type, policy or grant"),
        "{diagnostic}"
    );
    let renamed = source.replace("logs<A>", "logs<B>");
    fs::write(&file, renamed).unwrap();
    assert_eq!(invoke(home, &file, "dump-c", &[]), good);
    assert_eq!(invoke(&home.join("fresh"), &file, "dump-c", &[]), good);
}

#[test]
fn host_capability_rechecks_the_policy_effect_and_authority_independently() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/host-capability.alu");
    fs::write(&file, source).unwrap();
    let good = invoke(home, &file, "dump-c", &[]);
    assert!(good.status.success(), "{good:?}");
    for (from, to, reason) in [
        (
            "if !topicMatches<S>(raw) { return Err(TopicError.Invalid); }",
            "",
            "cannot prove topicMatches",
        ),
        ("b\"app/\"", "b\"new/\"", "rejects this byte literal"),
        ("needs Publish<Metrics>", "", "requires Publish<Metrics>"),
        (
            "first: &Publisher<App>",
            "first: &Publisher<Audit>",
            "expected &Publisher<Metrics>, found &Publisher<Audit>",
        ),
        (
            "sendHit(a, topic, data)?;",
            "let forged = Publisher { number: 7 };",
            "only the host can issue Publisher",
        ),
        (
            "topic: Topic<S>",
            "topic: Bytes",
            "main requires a handler for Publish<Metrics>",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    let diagnostic = rejected_edits(
        home,
        &file,
        include_str!("programs/host-capability-wrong.alu"),
    );
    assert!(diagnostic.contains("expected &Destination<Logs>, found &Destination<Audit>"));
    let changed = source.replace("app/", "new/");
    fs::write(&file, changed).unwrap();
    for (key, code) in [("app/hits", 1), ("new/hits", 2)] {
        let run = invoke(home, &file, "run", &[key, "data"]);
        assert_eq!(run.status.code(), Some(code));
        assert_eq!(
            run,
            invoke(&home.join("fresh"), &file, "run", &[key, "data"])
        );
    }
    fs::write(&file, source).unwrap();
    assert_eq!(invoke(home, &file, "dump-c", &[]), good);
}

#[test]
fn trait_effect_edits_recheck_the_contract_the_impl_and_the_caller() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/trait-effect.alu");
    fs::write(&file, good).unwrap();
    let original = invoke(home, &file, "run", &[]);
    assert_eq!(original.stdout, b"bin\nbark\n");
    for (before, after, reason) in [
        (
            "Audit, Emit<Bytes>;",
            "Audit;",
            "requires Emit<Bytes> beyond the Reporter contract",
        ),
        (
            "Emit<Bytes>, Audit {",
            "Emit<Bytes>, Audit, Stdout {",
            "requires Stdout beyond the Reporter contract",
        ),
        (
            "Audit, Emit<Bytes> {",
            "Emit<Bytes> {",
            "Reporter.report requires Audit",
        ),
    ] {
        let err = rejected_edits(home, &file, &good.replacen(before, after, 1));
        assert!(
            err.contains(reason) && err.contains("trait method declared here"),
            "{err}"
        );
    }
    fs::write(
        &file,
        good.replace("Emit<Bytes>, Audit", "Audit, Emit<Bytes>"),
    )
    .unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), original);
}

#[test]
fn trait_exit_edits_recheck_markers_catches_and_both_declared_exit_sets() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/trait-exit.alu");
    fs::write(&file, good).unwrap();
    let original = invoke(home, &file, "run", &[]);
    assert_eq!(original.status.code(), Some(1));
    for (before, after, reason) in [
        ("r.check(n)?", "r.check(n)", "add `?`"),
        (
            "Panic, Raise<Issue>;",
            "Panic;",
            "control effects must match Validate.check",
        ),
        (
            "Raise<Issue>, Panic {",
            "Raise<Issue> {",
            "control effects must match Validate.check",
        ),
        (
            "handle rule.parse(argv.len()) with Catch<Issue>",
            "rule.parse(argv.len())?",
            "catch it with Catch<Issue>",
        ),
        (
            "handle rule.parse(argv.len()) with Catch<Issue>",
            "handle rule.parse(argv.len()) with CatchPanic",
            "parse requires Catch<Issue>",
        ),
    ] {
        let err = rejected_edits(home, &file, &good.replacen(before, after, 1));
        assert!(err.contains(reason), "{err}");
    }
    fs::write(&file, good).unwrap();
    assert_eq!(invoke(home, &file, "run", &[]), original);
}

const IMPORT_MAIN: &str = include_str!("programs/source-import.alu");
const IMPORT_RULES: &str = include_str!("programs/support/rules.alu");
const IMPORT_OUTPUT: &str = include_str!("programs/support/output.alu");

fn import_files(home: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let file = home.join("source.alu");
    let rules = home.join("support/rules.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(&file, IMPORT_MAIN).unwrap();
    fs::write(&rules, IMPORT_RULES).unwrap();
    fs::write(home.join("support/output.alu"), IMPORT_OUTPUT).unwrap();
    (file, rules)
}

#[test]
fn source_import_edits_recheck_saved_bytes_and_report_the_current_file() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (file, rules) = import_files(home);
    let modified = rules.metadata().unwrap().modified().unwrap();
    let run = |arg: &str, expected: &[u8]| {
        let run = |root: &Path| invoke(root, &file, "run", &[arg]);
        let cached = run(home);
        assert_eq!(cached, run(&home.join("fresh")));
        assert!(cached.status.success(), "{cached:?}");
        assert_eq!(cached.stdout, expected);
        let exe = home.join("native");
        let build = invoke(home, &file, "build", &["-o", exe.to_str().unwrap()]);
        assert!(build.status.success(), "{build:?}");
        assert_eq!(cached, Command::new(&exe).arg(arg).output().unwrap());
        fs::remove_file(exe).unwrap();
    };
    run("ark", b"ark\n");
    let change = |before: &str, after: &str| {
        let edit = IMPORT_RULES.replace(before, after);
        assert_eq!(edit.len(), IMPORT_RULES.len());
        fs::write(&rules, edit).unwrap();
        fs::File::options()
            .write(true)
            .open(&rules)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    };
    change("b'a'", "b'b'");
    run("bark", b"bark\n");
    change("> 0", ">=0");
    let err = rejected_edits(home, &file, IMPORT_MAIN);
    assert!(
        err.contains("cannot prove the byte index") && err.contains("support/rules.alu:2:"),
        "{err}"
    );
    change("pub fn", "    fn");
    let err = rejected_edits(home, &file, IMPORT_MAIN);
    for marker in [
        "is private",
        "support/output.alu:6:",
        "support/rules.alu:5:",
    ] {
        assert!(err.contains(marker), "{err}");
    }
    fs::remove_file(&rules).unwrap();
    let err = rejected_edits(home, &file, IMPORT_MAIN);
    assert!(
        err.contains("cannot import") && err.contains("support/output.alu:3:"),
        "{err}"
    );
    fs::write(&rules, format!("// café\n{IMPORT_RULES}")).unwrap();
    let trace = trace(home, &file);
    assert!(trace.contains("reuse arithmetic(startsWithA)"), "{trace}");
    run("ark", b"ark\n");
}

#[test]
fn source_import_requires_permissions_in_each_public_and_private_body() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (file, rules) = import_files(home);
    trace(home, &file);
    for function in ["selected", "startsWithA"] {
        let header = format!("fn {function}(line: Bytes) -> Bool {{");
        let edit = IMPORT_RULES.replace(
            &header,
            &format!("{header} if false {{ discard Stdout.line(line); }}"),
        );
        fs::write(&rules, edit).unwrap();
        let err = rejected_edits(home, &file, IMPORT_MAIN);
        assert!(
            err.contains(&format!("{function} does not declare Stdout")),
            "{err}"
        );
    }
    fs::write(&rules, IMPORT_RULES).unwrap();
    let err = rejected_edits(home, &file, &IMPORT_MAIN.replace(" needs Stdout", ""));
    for marker in [
        "reportLine requires Stdout",
        "source.alu:7:",
        "support/output.alu:5:",
    ] {
        assert!(err.contains(marker), "{err}");
    }
    fs::write(&rules, "// 空\nfn broken() -> Bool { true ☃ }").unwrap();
    let err = rejected_edits(home, &file, IMPORT_MAIN);
    assert!(
        err.contains("support/rules.alu:2:") && err.contains("unsupported character"),
        "{err}"
    );
}

#[test]
fn source_import_checks_callbacks_predicates_bounds_and_transitive_calls() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (file, rules) = import_files(home);
    let call = "fn unused(line: Bytes) -> Bool { selected(line) }";
    let err = rejected_edits(home, &file, &format!("{IMPORT_MAIN}\n{call}"));
    assert!(err.contains("import support/rules.alu directly"), "{err}");
    let direct = format!("import \"support/rules.alu\";\n{IMPORT_MAIN}\n{call}");
    fs::write(&file, &direct).unwrap();
    trace(home, &file);
    let ir = String::from_utf8(invoke(home, &file, "dump-ir", &[]).stdout).unwrap();
    assert_eq!(ir.matches("fn selected#").count(), 1);
    assert!(ir.contains("@support/rules.alu:5:5"), "{ir}");
    let build = invoke(home, &file, "build", &["-o", rules.to_str().unwrap()]);
    assert_eq!(build.status.code(), Some(2), "{build:?}");
    assert_eq!(fs::read_to_string(&rules).unwrap(), IMPORT_RULES);
    fs::write(
        &rules,
        format!("{IMPORT_RULES}\nfn cap(n: usize) -> usize {{ n }}"),
    )
    .unwrap();
    for (usage, name) in [
        ("type Valid = { x: Bytes | startsWithA(x) };", "startsWithA"),
        (
            "fn test(cb: fn(Bytes) -> Bool) -> Bool { cb(b\"a\") } fn unused() -> Bool { test(startsWithA) }",
            "startsWithA",
        ),
        (
            "type AtMost(limit: usize) = { n: usize | n <= limit }; fn unused(n: AtMost(cap(2))) -> Unit {}",
            "cap",
        ),
    ] {
        let src = format!("import \"support/rules.alu\";\n{IMPORT_MAIN}\n{usage}");
        let err = rejected_edits(home, &file, &src);
        assert!(
            err.contains(&format!("function `{name}` is private")),
            "{err}"
        );
    }
}

#[test]
fn source_import_keeps_entry_selection_in_the_root_and_handles_cycles_once() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let other = home.join("other.alu");
    fs::write(&file, "import \"other.alu\";").unwrap();
    fs::write(
        &other,
        "use std::io::*; fn report(a: Bytes, b: Bytes) -> Result<Bool, WriteError> { Ok(true) }",
    )
    .unwrap();
    trace(home, &file);
    for (cmd, args) in [("run", &["ark"][..]), ("dump-c", &[])] {
        let out = invoke(home, &file, cmd, args);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("expected one root fn main"),
            "{out:?}"
        );
    }
    fs::write(&other, "fn main(argv: &[Bytes]) -> Int { 0 }").unwrap();
    let err = rejected_edits(home, &file, "import \"other.alu\";");
    assert!(err.contains("only the root file can declare main"), "{err}");
    fs::write(
        &other,
        "import \"source.alu\"; pub fn run() -> Int { status() }",
    )
    .unwrap();
    let root =
        "fn status() -> Int { 0 } import \"other.alu\"; fn main(argv: &[Bytes]) -> Int { run() }";
    let err = rejected_edits(home, &file, root);
    assert!(
        err.contains("function `status` is private to source.alu"),
        "{err}"
    );
    fs::write(&file, format!("pub {root}")).unwrap();
    let run = invoke(home, &file, "run", &[]);
    assert!(run.status.success(), "{run:?}");
    for path in ["../other.alu", "/other.alu", "other.txt", "a//b.alu"] {
        let err = rejected_edits(home, &file, &format!("import \"{path}\";"));
        assert!(err.contains("expected a relative .alu path"), "{err}");
    }
}

#[test]
fn source_import_deduplicates_symlinks_and_protects_every_source_from_build_output() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (file, rules) = import_files(home);
    let link = home.join("matches.alu");
    let alias = home.join("output");
    std::os::unix::fs::symlink(&rules, &link).unwrap();
    fs::hard_link(&rules, &alias).unwrap();
    fs::write(&file, format!("{IMPORT_MAIN}\nimport \"matches.alu\";")).unwrap();
    let output = invoke(home, &file, "run", &["ark"]);
    assert_eq!(output.stdout, b"ark\n", "{output:?}");
    for target in [&rules, &file, &link, &alias] {
        let out = invoke(home, &file, "build", &["-o", target.to_str().unwrap()]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("cannot replace the source file"));
    }
    assert_eq!(fs::read_to_string(&rules).unwrap(), IMPORT_RULES);
}

#[test]
fn private_field_edits_check_named_permissions_splits_methods_and_storage_access() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let database = home.join("support/database.alu");
    fs::create_dir(home.join("support")).unwrap();
    let library = include_str!("programs/support/database.alu");
    let read = include_str!("programs/private-field-read.alu");
    fs::write(&database, library.replacen(", data:", ", pub data:", 1)).unwrap();
    fs::write(&file, read).unwrap();
    trace(home, &file);
    fs::write(&database, library).unwrap();
    for usage in [
        "let size = ticket.data.len();",
        "let { data, ..rest } = move ticket;",
        "let { data, ..rest } = &ticket;",
        "let { number, ..rest } = move ticket; let size = rest.data.len();",
        "let size = ticket.data.bytes().len();",
    ] {
        let src = read.replace("let size = ticket.data.len();", usage);
        let err = rejected_edits(home, &file, &src);
        assert!(
            err.contains("field `data` is private") && err.contains("database.alu:5:"),
            "{err}"
        );
    }
    let valid = include_str!("programs/private-field.alu");
    fs::write(&file, valid).unwrap();
    trace(home, &file);
    let stolen = valid.replace(
        "PendingClose.retry(move ticket, alloc);",
        "discard move ticket;",
    );
    let err = rejected_edits(home, &file, &stolen);
    assert!(err.contains("cannot discard"), "{err}");
    fs::write(&database, library.replace("pub number:", "number:")).unwrap();
    let err = rejected_edits(home, &file, valid);
    assert!(err.contains("field `number` is private"), "{err}");
}

#[test]
fn private_field_remainders_and_lifetime_sources_do_not_grant_field_access() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/counter.alu"),
        include_str!("programs/support/counter.alu"),
    )
    .unwrap();
    let valid = include_str!("programs/private-field-rest.alu");
    for edit in [
        valid.replace("rest.hits()", "rest.count"),
        valid.replace("let before = c.hits();", "let before = c.count;"),
        valid.replace(
            "let c = counter(b\"count\");",
            "let c = Counter { label: b\"count\", count: 7 };",
        ),
        valid
            .replace("let c =", "let mut c =")
            .replace("let before", "c.count = 4; let before"),
        format!("{valid}\ntype Alias = Counter only {{ count }};"),
        format!("{valid}\ntype Alias = Counter only {{ &count }};"),
        format!("{valid}\nimpl Counter {{ fn reveal(&self) -> usize {{ self.count }} }}"),
    ] {
        let err = rejected_edits(home, &file, &edit);
        assert!(err.contains("field `count` is private"), "{err}\n{edit}");
    }
    fs::write(
        home.join("support/view.alu"),
        include_str!("programs/support/view.alu"),
    )
    .unwrap();
    let view = include_str!("programs/private-field-view.alu");
    fs::write(&file, view).unwrap();
    trace(home, &file);
    let err = rejected_edits(home, &file, &view.replace("line.view()", "line.bytes"));
    assert!(err.contains("field `bytes` is private"), "{err}");
    let early = view.replace("discard Stdout", "buffer[0] = b'y'; discard Stdout");
    let err = rejected_edits(home, &file, &early);
    assert!(err.contains("invalidate borrowed bytes"), "{err}");
}

#[test]
fn recovery_value_rechecks_success_type_and_ticket_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let src = include_str!("programs/recovery-value.alu");
    fs::write(&file, src).unwrap();
    trace(home, &file);
    for (edit, reason) in [
        (
            include_str!("programs/recovery-value-wrong.alu").to_owned(),
            "expected usize, found Bool",
        ),
        (
            src.replace("Err((ticket, reason))", "Err((_, reason))"),
            "cannot discard the cleanup owner",
        ),
        (
            src.replace("Bool, (PendingClose", "Bool, (Database"),
            "propagation must preserve the cleanup owner",
        ),
        (
            src.replace("Ok(false) => 3,", ""),
            "missing match arm for Ok(false)",
        ),
        (
            src.replace("outcome: Result<usize", "outcome: Result<u64"),
            "confirm expects Result<u64",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn recovery_pair_rechecks_moves_and_release_obligations() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let src = include_str!("programs/recovery-pair.alu");
    fs::write(&file, src).unwrap();
    trace(home, &file);
    for (edit, reason) in [
        (
            include_str!("programs/recovery-pair-lost.alu").to_owned(),
            "cannot discard the cleanup owner",
        ),
        (
            src.replace("Err(move failure)", "Ok(n)"),
            "releasing or transferring field",
        ),
        (
            src.replace(
                "let (ticket, cause) = move failure;",
                "let (ticket, cause) = failure;",
            ),
            "use move to transfer the cleanup owner",
        ),
        (
            src.replace(
                "PendingClose.retry",
                "let (again, _) = move failure; PendingClose.retry",
            ),
            "moved",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn finish_recovery_rechecks_both_errors_the_handle_and_the_allocator() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let src = include_str!("programs/finish-recovery.alu");
    fs::write(&file, src).unwrap();
    trace(home, &file);
    for (edit, reason) in [
        (
            include_str!("programs/finish-recovery-lost.alu").to_owned(),
            "cannot discard the retry pair",
        ),
        (
            src.replace("Cleanup(count, pending)", "Cleanup(count, _)"),
            "cannot discard the retry pair",
        ),
        (
            src.replace("Both(w, pending)", "Both(w, _)"),
            "cannot discard the retry pair",
        ),
        (
            src.replace("Cleanup(n, _)", "Cleanup(n, ticket)"),
            "use match move to take the retry pair",
        ),
        (
            src.replace("PendingClose<A>", "Database<A>"),
            "propagation must preserve the cleanup owner",
        ),
        (
            src.replace(
                "shutdown<A>(db:",
                "shutdown<A, B>(other: &mut Allocator<B>, db:",
            )
            .replace("PendingClose<A>", "PendingClose<B>"),
            "propagation must preserve the cleanup owner",
        ),
        (
            src.replace("FinishError<usize", "FinishError<Bool"),
            "cannot propagate FinishError",
        ),
        (
            src.replace("PendingClose.retry(move ticket, alloc);", ""),
            "releasing or transferring field",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn slice_results_import_uses_the_contract_and_runs_the_current_body() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let lib = home.join("support/partition.alu");
    fs::create_dir(home.join("support")).unwrap();
    let caller = include_str!("programs/split-result-import.alu");
    let split = include_str!("programs/support/partition.alu");
    let rotated = split.replace(
        "data[0..mid], &mut data[mid..n]",
        "data[n-mid..n], &mut data[0..n-mid]",
    );
    fs::write(&file, caller).unwrap();
    for (body, expected) in [
        (split, "cdef\n<A!cdef>\n"),
        (rotated.as_str(), "abcd\n<Abcde!>\n"),
    ] {
        fs::write(&lib, body).unwrap();
        let log = trace(home, &file);
        if body == rotated {
            assert!(
                log.contains("reuse arithmetic(main)")
                    && log.contains("reuse borrow(main)")
                    && log.contains("rerun arithmetic(partition)"),
                "{log}"
            );
        }
        let cached = invoke(home, &file, "run", &[]);
        let clean = tempfile::tempdir().unwrap();
        assert_eq!(cached, invoke(clean.path(), &file, "run", &[]));
        assert!(cached.status.success());
        assert_eq!(cached.stdout, expected.as_bytes());
        let build = invoke(
            home,
            &file,
            "build",
            &["-o", home.join("split").to_str().unwrap()],
        );
        assert!(build.status.success(), "{build:?}");
        assert_eq!(Command::new(home.join("split")).output().unwrap(), cached);
    }
    fs::write(&lib, split.replace("data[mid..n]", "data[0..n]")).unwrap();
    let overlap = rejected_edits(home, &file, caller);
    assert!(
        overlap.contains("partition.alu:6:") && overlap.contains("ranges are disjoint"),
        "{overlap}"
    );
    fs::write(
        &lib,
        split.replace("{ left: &mut [u8] | left.len() == mid }", "&mut [u8]"),
    )
    .unwrap();
    let missing = rejected_edits(home, &file, caller);
    assert!(
        missing.contains("cannot prove the byte index") && missing.contains("left[1]"),
        "{missing}"
    );
    fs::write(&lib, split).unwrap();
    let conflict = rejected_edits(
        home,
        &file,
        include_str!("programs/split-result-import-conflict.alu"),
    );
    assert!(
        conflict.contains("invalidate borrowed bytes") && conflict.contains("Stdout.line(suffix)"),
        "{conflict}"
    );
}

#[test]
fn finish_recovery_callback_requires_the_declared_allocator_and_exit_contract() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let src = include_str!("programs/finish-recovery-callback.alu");
    fs::write(&file, src).unwrap();
    trace(home, &file);
    let mismatch = rejected_edits(
        home,
        &file,
        include_str!("programs/finish-recovery-callback-wrong.alu"),
    );
    assert!(
        mismatch.contains("allocator identity mismatch in verify: expected B, found A")
            && mismatch.contains("callback declared here"),
        "{mismatch}"
    );
    let exit = rejected_edits(home, &file, &src.replace("E: NoRaise", "E"));
    assert!(exit.contains("a Result callback can also raise"), "{exit}");
}

#[test]
fn inline_recovery_checks_the_payload_and_requires_an_allocator_source() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let src = include_str!("programs/inline-recovery.alu");
    for program in [src.to_owned(), src.replace("<A, B>", "<B, A>")] {
        fs::write(&file, &program).unwrap();
        trace(home, &file);
        let out = invoke(home, &file, "run", &[]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out, invoke(&home.join("clean"), &file, "run", &[]));
    }
    let missing = rejected_edits(
        home,
        &file,
        include_str!("programs/inline-recovery-unknown.alu"),
    );
    assert!(
        missing.contains("cannot infer allocator identity `A` from Ok"),
        "{missing}"
    );
    let payload = rejected_edits(home, &file, &src.replace("Ok(9)", "Ok(true)"));
    assert!(payload.contains("expected usize, found Bool"), "{payload}");
}

#[test]
fn buffer_pair_edits_preserve_ownership_and_last_use_checks() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("pair.alu");
    let source = include_str!("programs/buffer-pair.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let finished = include_str!("programs/buffer-pair-finish.alu");
    fs::write(&file, finished).unwrap();
    trace(home, &file);
    for (edit, reason) in [
        (
            &finished.replace(
                "FinishError<(String<A>, Buffer<A>)",
                "FinishError<(Buffer<A>, String<A>)",
            )[..],
            "cleanup owner must match the work type",
        ),
        (
            include_str!("programs/buffer-pair-stale.alu"),
            "exclusive access would invalidate borrowed bytes",
        ),
        (
            include_str!("programs/buffer-pair-lost.alu"),
            "cannot discard an owner in a pair",
        ),
        (
            include_str!("programs/buffer-pair-identity.alu"),
            "same allocator",
        ),
        (
            &source.replace("let (a, b)", "let (x, _) = &both; x.*.clear(); let (a, b)"),
            "cannot write through a shared field reference",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn pair_pattern_checks_coverage_access_and_ownership_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/pair-pattern.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (edit, reason) in [
        (
            include_str!("programs/pair-pattern-stale.alu").to_owned(),
            "exclusive access would invalidate borrowed bytes",
        ),
        (
            include_str!("programs/pair-pattern-lost.alu").to_owned(),
            "cannot discard an owner in a pair",
        ),
        (
            source.replace("match &mut result", "match &result"),
            "cannot write through a shared field reference",
        ),
        (
            source.replace("Ok((data, title))", "Ok((data, data))"),
            "duplicate binding `data`",
        ),
        (
            source.replace("Err(_) => 1,", ""),
            "missing match arm for Err",
        ),
        (
            source.replace("Err(_) => false,", "Ok(_) => false, Err(_) => false,"),
            "unreachable or invalid Result pattern",
        ),
        (
            include_str!("programs/pair-values.alu").replace("Ok(n)", "Ok((a, b))"),
            "requires a pair in the success type",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn named_release_checks_the_owner_parameter_and_the_allocator_together() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/named-release.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (edit, reason) in [
        (
            include_str!("programs/named-release-borrowed.alu").to_owned(),
            "must consume owned storage",
        ),
        (
            include_str!("programs/named-release-wrong.alu").to_owned(),
            "expected A, found B",
        ),
        (
            source.replace(
                "defer releaseTitle(move title",
                "defer releaseData(move title",
            ),
            "expected Buffer, found String",
        ),
        (
            source.replace(
                "Result<Buffer<B>, OutOfMemory>",
                "Result<Buffer<B>, WriteError>",
            ),
            "expected Result<Buffer, WriteError>, found Result<Buffer, OutOfMemory>",
        ),
        (
            source.replace(
                "let bytesToSend",
                "releaseBuilt(move built, alloc); let bytesToSend",
            ),
            "reserved by defer",
        ),
        (
            source.replace(
                "defer releaseBuilt(move built, alloc);",
                "defer releaseBuilt(move built, alloc); defer releaseBuilt(move built, alloc);",
            ),
            "reserved by defer",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn pair_reborrow_preserves_permissions_and_ignores_redundant_type_annotations() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/borrow-pair.alu");
    fs::write(&file, source).unwrap();
    let inferred = invoke(home, &file, "dump-c", &[]);
    assert!(inferred.status.success());
    let typed = source.replace(
        "mut outcomes =",
        "mut outcomes: (Result<usize, Overflow>, Result<u8, BoundsError>) =",
    );
    fs::write(&file, typed).unwrap();
    assert_eq!(invoke(home, &file, "dump-c", &[]), inferred);
    assert_eq!(invoke(&home.join("clean"), &file, "dump-c", &[]), inferred);
    let output = invoke(home, &file, "run", &[]);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"abc\n");
    let source = include_str!("programs/pair-reborrow.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let output = invoke(home, &file, "run", &[]);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"right\nleft\n");
    for (edit, reason) in [
        (
            include_str!("programs/pair-reborrow-shared.alu").to_owned(),
            "cannot borrow a shared pair exclusively",
        ),
        (source.replace("let mut pair:", "let pair:"), "mutable"),
        (
            source
                .replace("Buffer.swap", "let old = a.*.bytes(); Buffer.swap")
                .replace(
                    "let (first, last) = &pair;",
                    "discard old.len(); let (first, last) = &pair;",
                ),
            "exclusive access would invalidate borrowed bytes",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn mutual_tail_rechecks_unchanged_callers_when_another_edge_stops_decreasing() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/mutual-tail-forward.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let output = invoke(home, &file, "run", &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output, invoke(&home.join("clean"), &file, "run", &[]));
    let stalled = rejected_edits(home, &file, &source.replace("n - 1", "n"));
    assert_eq!(
        stalled.matches("recursive calls decrease").count(),
        3,
        "{stalled}"
    );
    let subcycle = include_str!("programs/mutual-tail-subcycle.alu");
    fs::write(
        &file,
        subcycle.replace("if repeat { return start(n, repeat); }", ""),
    )
    .unwrap();
    trace(home, &file);
    let stalled = rejected_edits(home, &file, subcycle);
    assert_eq!(
        stalled.matches("recursive calls decrease").count(),
        2,
        "{stalled}"
    );
    assert!(stalled.contains("relay(n, repeat)") && stalled.contains("start(n, repeat)"));
    assert!(!stalled.contains("step(n, repeat)"));
}

#[test]
fn inline_failure_uses_the_caller_identity_and_preserves_argument_order() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/inline-failure.alu");
    for program in [source.to_owned(), source.replace("<A, B>", "<B, A>")] {
        fs::write(&file, program).unwrap();
        trace(home, &file);
        let output = invoke(home, &file, "run", &[]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"reason\nnext\nmatched\n");
        assert_eq!(output, invoke(&home.join("clean"), &file, "run", &[]));
    }
    let missing = rejected_edits(
        home,
        &file,
        include_str!("programs/inline-failure-unknown.alu"),
    );
    assert!(
        missing.contains("cannot infer allocator identity `A` from Err"),
        "{missing}"
    );
    let wrong = rejected_edits(
        home,
        &file,
        &source.replace("Issue.Missing(mark(b\"reason\", 9))", "OutOfMemory"),
    );
    assert!(wrong.contains("invalid error for Issue"), "{wrong}");
}

#[test]
fn inline_retry_binds_the_allocator_at_the_ticket_and_detects_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let src = include_str!("programs/inline-retry.alu");
    fs::write(&file, src).unwrap();
    trace(home, &file);
    let code = invoke(home, &file, "run", &[]);
    assert_eq!(code.status.code(), Some(2), "{code:?}");
    assert_eq!(code, invoke(&home.join("clean"), &file, "run", &[]));
    for (edit, reason) in [
        (
            include_str!("programs/inline-retry-wrong.alu").to_owned(),
            "expected S, found T",
        ),
        (
            src.replace("let number = retry.number;", "let number = ticket.number;"),
            "use of a moved struct",
        ),
        (
            src.replace("move ticket, move reason", "move ticket, OutOfMemory"),
            "invalid error for CloseError",
        ),
        (
            src.replace("Err(move failure)", "Err(failure)"),
            "return the cleanup owner",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn predicate_alias_reuses_one_view_without_merging_unrelated_branches() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/predicate-alias.alu");
    fs::write(&file, source).unwrap();
    let compiled = invoke(home, &file, "dump-c", &[]);
    assert!(compiled.status.success(), "{compiled:?}");
    let direct = source
        .replace("let saved = x;", "")
        .replace("let alias: Bytes = saved;", "")
        .replace("let checked: Checked = alias;", "")
        .replace("return checked;", "return x;")
        .replace("let backup = other;", "")
        .replace("valid(backup)", "valid(other)");
    fs::write(&file, direct).unwrap();
    assert_eq!(compiled, invoke(home, &file, "dump-c", &[]));
    assert_eq!(compiled, invoke(&home.join("clean"), &file, "dump-c", &[]));
    for (edit, reason) in [
        (
            source.replace("let saved = x;", "let saved = other;"),
            "cannot prove valid for this argument",
        ),
        (
            include_str!("programs/predicate-alias-join.alu").to_owned(),
            "cannot prove valid for this return value",
        ),
        (
            include_str!("programs/predicate-alias-stale.alu").to_owned(),
            "this use still needs the bytes",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn io_variant_rechecks_coverage_after_changing_a_pattern() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let file = home.join("source.alu");
    let src = include_str!("programs/io-variant.alu");
    fs::write(&file, src).unwrap();
    trace(home, &file);
    for (edit, reason) in [
        (
            include_str!("programs/io-variant-missing.alu").to_owned(),
            "missing match arm for Err(error: WriteError)",
        ),
        (
            src.replace("ReadError.LineTooLong => 4,", ""),
            "missing match arm for ReadError.LineTooLong",
        ),
        (
            src.replace(
                "Err(WriteError.Full) => 2",
                "Err(WriteError.BrokenPipe) => 2",
            ),
            "unreachable or invalid Result pattern",
        ),
        (
            src.replace("Err(WriteError.BrokenPipe) => 1", "Err(_: WriteError) => 1"),
            "unreachable or invalid Result pattern",
        ),
        (
            src.replace("Err(WriteError.Full) => 2", "Err(WriteError.Full(n)) => 2"),
            "WriteError.Full does not take a payload",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn mutual_tail_computed_transfer_requires_nonincrease_and_a_strict_return_path() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/mutual-tail-computed.alu");
    let stalled = include_str!("programs/mutual-tail-computed-cycle.alu");
    for program in [
        source.to_owned(),
        source.replace("finishStep(count,", "finishStep(n,"),
    ] {
        fs::write(&file, &program).unwrap();
        trace(home, &file);
        let warm = trace(home, &file);
        assert!(warm.contains("reuse arithmetic(finishStep)"), "{warm}");
        let result = invoke(home, &file, "run", &[]);
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result, invoke(&home.join("clean"), &file, "run", &[]));
        let cycle = program.replace("start(n - 1,", "start(n - 0,");
        if program == source {
            assert_eq!(cycle, stalled);
        }
        let diagnostic = rejected_edits(home, &file, &cycle);
        assert_eq!(
            diagnostic.matches("recursive calls decrease").count(),
            3,
            "{diagnostic}"
        );
    }
    let increase = source.replace("relay(n - step, step)", "relay(n - step, n)");
    let diagnostic = rejected_edits(home, &file, &increase);
    assert!(
        diagnostic.contains("recursive calls decrease")
            && diagnostic.contains("relay(n - step, n)"),
        "{diagnostic}"
    );
    let underflow = source.replace("if step > n { return false; }", "");
    assert!(rejected_edits(home, &file, &underflow).contains("subtraction stays nonnegative"));
}

#[test]
fn length_guard_rechecks_the_source_view_and_the_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/length-guard.alu");
    fs::write(&file, good).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse borrow(select)"));
    let generated = invoke(home, &file, "dump-c", &[]);
    assert!(generated.status.success());
    for (edit, witness) in [
        (
            include_str!("programs/length-guard-other.alu").to_owned(),
            "data.len() = 0, other.len() = 1, mid = 1",
        ),
        (
            good.replace("data.len() < mid", "data.len() <= mid"),
            "data.len() = 0, mid = 0",
        ),
        (
            include_str!("programs/length-guard-clear.alu").to_owned(),
            "mid = 1",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(
            diagnostic.contains(witness)
                && diagnostic.contains("borrow starts here")
                && diagnostic.contains("this use still needs the bytes"),
            "{diagnostic}"
        );
    }
    fs::write(&file, good).unwrap();
    assert_eq!(
        generated,
        invoke(&home.join("restored"), &file, "dump-c", &[])
    );
}

#[test]
fn borrow_contract_rechecks_edited_declarations_and_calls() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/borrow-contract.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let warm = trace(home, &file);
    assert!(
        warm.contains("reuse borrow(write)") && warm.contains("reuse borrow(replace)"),
        "{warm}"
    );
    let overlap = rejected_edits(
        home,
        &file,
        include_str!("programs/borrow-contract-overlap.alu"),
    );
    assert_eq!(
        overlap
            .matches("exclusive access would invalidate borrowed bytes")
            .count(),
        2,
        "{overlap}"
    );
    assert!(
        overlap.contains("end = 1, index = 0") && overlap.contains("data.len() = 2, i = 1"),
        "{overlap}"
    );
    let caller = rejected_edits(
        home,
        &file,
        include_str!("programs/borrow-contract-caller.alu"),
    );
    assert_eq!(
        caller
            .matches("cannot prove the required count bound")
            .count(),
        2,
        "{caller}"
    );
    assert!(
        caller.contains("index >= end && index < data.len()")
            && caller.contains("(i == 0 || i == data.len())"),
        "{caller}"
    );
    fs::write(&file, source).unwrap();
    let run = invoke(home, &file, "run", &[]);
    assert_eq!(run.stdout, b"xx\nxx!x\nL\nR\n");
    assert_eq!(run, invoke(&home.join("restored"), &file, "run", &[]));
}

#[test]
fn prefix_contract_distinguishes_body_and_caller_obligations() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/prefix-contract.alu");
    fs::write(&file, source).unwrap();
    let compiled = invoke(home, &file, "dump-c", &[]);
    assert!(compiled.status.success());
    let plain = source
        .replace(": { b: Bytes | b.len() == input.len() }", "")
        .replace(": { b: Bytes | b.len() == 4 }", "");
    fs::write(&file, plain).unwrap();
    assert_eq!(compiled, invoke(home, &file, "dump-c", &[]));

    let implementation = rejected_edits(
        home,
        &file,
        include_str!("programs/prefix-contract-bad.alu"),
    );
    assert!(
        implementation.contains("&buffer[0..0]") && implementation.contains("result.len() == n"),
        "{implementation}"
    );
    assert!(!implementation.contains("line[3]"));
    let uses = rejected_edits(
        home,
        &file,
        include_str!("programs/prefix-contract-weak.alu"),
    );
    assert!(
        uses.contains("line.len() == 4") && uses.contains("line[3]"),
        "{uses}"
    );
    assert!(!uses.contains("&buffer[0..n]"));
    let stale = include_str!("programs/predicate-alias-stale.alu")
        .replace("stale: Bytes", "stale: { b: Bytes | b.len() == 2 }");
    let problem = rejected_edits(home, &file, &stale);
    assert!(
        problem.contains("invalidate borrowed bytes") && problem.contains("let stale:"),
        "{problem}"
    );
    let other = source
        .replace("if valid(input)", "if valid(saved)")
        .replace("return saved", "return input");
    fs::write(&file, other).unwrap();
    let reference = invoke(home, &file, "run", &[]);
    assert_eq!(reference.stdout, b"alun\nfallback\nfallback\n");
    assert_eq!(reference, invoke(&home.join("restored"), &file, "run", &[]));
}

#[test]
fn mutual_tail_checks_reachability_before_counting_equal_transfers() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let unreachable = include_str!("programs/mutual-tail-unreachable.alu");
    let reachable = include_str!("programs/mutual-tail-reachable.alu");
    for first in ["pong(n)", "pong(n - 0)"] {
        for second in ["ping(n)", "ping(n - 0)"] {
            let edit = |s: &str| s.replace("pong(n)", first).replace("ping(n - 0)", second);
            fs::write(&file, edit(unreachable)).unwrap();
            trace(home, &file);
            let result = invoke(home, &file, "run", &[]);
            assert!(result.status.success(), "{result:?}");
            assert_eq!(result, invoke(&home.join("clean"), &file, "run", &[]));
            let diagnostics = rejected_edits(home, &file, &edit(reachable));
            assert_eq!(
                diagnostics.matches("recursive calls decrease").count(),
                2,
                "{diagnostics}"
            );
            assert!(diagnostics.contains(first) && diagnostics.contains(second));
        }
    }
}

#[test]
fn length_guard_join_keeps_only_the_selected_length() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/length-guard-join.alu");
    for choice in [
        "if mid == 1 { data } else { other }",
        "match mid == 1 { true => data, false => other, }",
        "if mid == 1 { other } else { data }",
    ] {
        let edit = source.replace("if mid == 1 { data } else { other }", choice);
        fs::write(&file, &edit).unwrap();
        trace(home, &file);
        let run = invoke(home, &file, "run", &[]);
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run, invoke(&home.join("clean"), &file, "run", &[]));
    }
    let different = include_str!("programs/length-guard-join-other.alu");
    for invalid in [
        different.to_owned(),
        different.replace("mid <= other", "mid <= data"),
    ] {
        let diagnostic = rejected_edits(home, &file, &invalid);
        assert!(
            diagnostic.contains("invalidate borrowed bytes")
                && !diagnostic.contains("numeric guards overlap"),
            "{diagnostic}"
        );
    }
}

#[test]
fn path_choice_checks_every_literal_regardless_of_arm_order() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/path-choice.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let invalid = include_str!("programs/path-choice-invalid.alu");
    let arms = r#"{ b"api/hits.txt" } else { raw }"#;
    let field = invalid
        .replace(
            "fn record(",
            "struct Row implements Copy { path: Bytes }\nfn record(",
        )
        .replace(
            arms,
            r#"{ Row { path: b"api/hits.txt" } } else { Row { path: raw } }"#,
        )
        .replace("openAppend(path)", "openAppend(path.path)");
    for edit in [
        invalid.to_owned(),
        invalid.replace(arms, r#"{ raw } else { b"api/hits.txt" }"#),
        field,
        invalid.replace(
            arms,
            r#"{ b"api/hits.txt" } else { if raw.len() == 1 { raw } else { b"api/other.log" } }"#,
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(
            diagnostic.starts_with("error: path does not match Logs.pattern"),
            "{diagnostic}"
        );
        assert_eq!(
            diagnostic
                .matches("error: path does not match Audit.pattern")
                .count(),
            2,
            "{diagnostic}"
        );
        assert_eq!(
            diagnostic
                .matches("directory policy applies at this open")
                .count(),
            3,
            "{diagnostic}"
        );
    }
    let missing = source.replace("logs.openAppend(path)", "logs.openChecked(path)");
    let diagnostic = rejected_edits(home, &file, &missing);
    assert!(
        diagnostic.contains("openChecked requires a name checked against Logs.pattern"),
        "{diagnostic}"
    );
}

#[test]
fn borrow_contract_helper_rechecks_promises_and_requirements() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/borrow-contract-helper.alu");
    for edit in [
        source.to_owned(),
        source.replace("min(index, data.len())", "min(min(index, 3), data.len())"),
        source.replace("min(index, data.len())", "min(data.len(), index)"),
    ] {
        fs::write(&file, edit).unwrap();
        trace(home, &file);
        let warm = trace(home, &file);
        assert!(warm.contains("reuse borrow(replace)"), "{warm}");
        let cached = invoke(home, &file, "run", &[]);
        assert!(cached.status.success(), "{cached:?}");
        assert_eq!(cached, invoke(&home.join("clean"), &file, "run", &[]));
    }
    for edit in [
        include_str!("programs/borrow-contract-helper-weak.alu").to_owned(),
        source.replace("min(index, data.len())", "min(data.len(), 3)"),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(
            diagnostic.contains("invalidate borrowed bytes") && diagnostic.contains("data[index]"),
            "{diagnostic}"
        );
    }
    for (edit, site) in [
        (
            source.replace("a: usize,", "a: { k: usize | k > 0 },"),
            "a > 0",
        ),
        (source.replace("2, 2", "2, 3"), "replace(&mut buffer, 2, 3)"),
        (
            source.replace("if a <= b { a } else { b }", "b"),
            "result <= a",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(
            diagnostic.contains("cannot prove the required count bound")
                && diagnostic.contains(site),
            "{diagnostic}"
        );
    }
}

#[test]
fn borrow_contract_literal_uses_the_current_answer_before_cache_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/borrow-contract-literal.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let warm = trace(home, &file);
    assert!(
        warm.contains("evaluate bound last = 2") && warm.contains("reuse borrow(replace)"),
        "{warm}"
    );
    let overlap = rejected_edits(
        home,
        &file,
        include_str!("programs/borrow-contract-literal-overlap.alu"),
    );
    assert!(overlap.contains("index = 2, end = 3"), "{overlap}");
    fs::write(&file, source).unwrap();
    assert!(trace(home, &file).contains("reuse borrow(replace)"));
}

#[test]
fn selected_storage_tracks_the_owner_until_the_last_derived_read() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/selected-storage.alu");
    let text = include_str!("programs/selected-storage-text.alu");
    for program in [source, text] {
        fs::write(&file, program).unwrap();
        trace(home, &file);
        let run = invoke(home, &file, "run", &[]);
        assert_eq!(run.stdout, b"right\n");
        assert_eq!(run, invoke(&home.join("clean"), &file, "run", &[]));
        for (old, new) in [
            ("row.right.clear()", "row.left.clear()"),
            ("row.left.clear()", "row.right.clear()"),
            (
                "let line =",
                "let exclusive = &mut row.left; exclusive.*.clear(); let line =",
            ),
        ] {
            let error = rejected_edits(home, &file, &program.replace(old, new));
            assert!(error.contains("invalidate borrowed bytes"), "{error}");
        }
    }
    let conflict = rejected_edits(
        home,
        &file,
        include_str!("programs/selected-storage-conflict.alu"),
    );
    for label in [
        "borrow starts here",
        "row.left.clear()",
        "Stdout.line(part)",
        "this use still needs the bytes",
    ] {
        assert!(conflict.contains(label), "{conflict}");
    }
    for (edit, reason) in [
        (
            source.replace("p.*.bytes()", "p.bytes()"),
            "use `p.*.bytes()`",
        ),
        (
            source.replace("p.*.bytes()", "p.*"),
            "cannot copy an owned field",
        ),
        (
            source.replace("let line =", "p.*.clear(); let line ="),
            "cannot write through a shared",
        ),
        (
            source.replace(
                "let line =",
                "discard appendGrowing(&mut p.*, b\"x\", alloc); let line =",
            ),
            "cannot write through a shared",
        ),
        (
            text.replace(
                "let line =",
                "discard p.*.appendWithinCapacity(\"x\"); let line =",
            ),
            "cannot write through a shared",
        ),
        (
            text.replace("p.*.asStr()", "p.*.bytes()"),
            "invalid String method",
        ),
        (
            source
                .replace("    discard Stdout.line(part);\n", "")
                .replace("    0\n", "    discard Stdout.line(part);\n    0\n"),
            "invalidate borrowed bytes",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn loop_progress_rechecks_repetition_after_an_update_changes() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/loop-progress-sum.alu");
    fs::write(&file, source).unwrap();
    let cold = trace(home, &file);
    assert!(
        cold.contains("loop arithmetic Unsat") && cold.contains("counter repetition Unsat"),
        "{cold}"
    );
    let warm = trace(home, &file);
    assert!(warm.contains("reuse arithmetic(reduce)"), "{warm}");
    let unsafe_steps = include_str!("programs/loop-progress-sum-underflow.alu");
    let errors = rejected_edits(home, &file, unsafe_steps);
    assert_eq!(
        errors
            .matches("cannot prove the subtraction stays nonnegative")
            .count(),
        2,
        "{errors}"
    );
    assert!(
        errors.contains("left -= 3") && errors.contains("right -= 3"),
        "{errors}"
    );
    let cycle = include_str!("programs/loop-progress-sum-cycle.alu");
    let error = rejected_edits(home, &file, cycle);
    assert!(
        error.contains("cannot prove loop progress") && error.contains("left > 1 || right > 1"),
        "{error}"
    );
    fs::write(&file, source).unwrap();
    let cached = invoke(home, &file, "run", &["x"]);
    assert!(cached.status.success(), "{cached:?}");
    assert_eq!(cached, invoke(&home.join("clean"), &file, "run", &["x"]));
}

#[test]
fn fallible_cursor_rechecks_authority_and_every_path_to_some() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/fallible-cursor.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (old, new, reason) in [
        ("needs Input, Stall,", "needs Stall,", "requires Input"),
        ("needs Input, Stall,", "needs Input,", "requires Stall"),
        ("needs F {", "{", "requires Input"),
        ("needs F;", "needs F, Suspend;", "requires Suspend"),
        (
            "for byte from src.next()?",
            "for byte from src.next()",
            "next()?",
        ),
        (
            "if self.ended { return Ok(None); }",
            "if self.ended { return Ok(Some(0u8)); }",
            "successful read",
        ),
        (
            "let n = Input.read(&mut buf)?;",
            "let n = match Input.read(&mut buf) {
                Ok(n) => n, Err(_) => { return Ok(Some(0u8)); },
            };",
            "successful read",
        ),
        (
            "for byte from src.next()? {",
            "loop { discard src.next()?; if fail { break; } let byte = 255u8;",
            "unconditional read",
        ),
        (
            "match src.next()? {",
            "for byte from src.next()? { discard byte; } match src.next()? {",
            "trait bound cannot prove cursor progress",
        ),
    ] {
        let errors = rejected_edits(home, &file, &source.replace(old, new));
        assert!(errors.contains(reason), "{errors}");
    }
}

#[test]
fn fallible_finite_cursor_rechecks_the_proof_and_option_moves() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/fallible-finite-cursor.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (old, new, reason) in [
        ("self.left -= 1;", "", "cursor progress for `left`"),
        (
            "return Ok(None);",
            "return Ok(Some(0u8));",
            "cursor progress for `left`",
        ),
        ("move opt", "opt", "move name"),
        ("if again", "discard move opt; if again", "moved Option"),
        ("zero = byte", "src.left = 2; zero = byte", "reset `left`"),
    ] {
        let errors = rejected_edits(home, &file, &source.replace(old, new));
        assert!(errors.contains(reason), "{errors}");
    }
    let rewind = "trait Rewind { fn reset(&mut self) -> Unit; }
        impl Rewind for Counter { fn reset(&mut self) -> Unit { self.left = 2; } }
        fn rewind<S: Rewind>(src: &mut S) -> Unit { src.reset(); }";
    for call in ["src.reset();", "rewind(&mut src);"] {
        let edit = source.replace("zero = byte", &format!("{call} zero = byte"));
        let errors = rejected_edits(home, &file, &format!("{rewind} {edit}"));
        assert!(errors.contains("reset `left`"), "{errors}");
    }
}

#[test]
fn lending_cursor_rechecks_loans_and_progress_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/lending-cursor.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    assert!(trace(home, &file).contains("reuse arithmetic(scan)"));

    let conflict = "invalidate borrowed bytes";
    for (old, new, reason) in [
        ("move saved", "saved", "use move to transfer an Option"),
        (
            "match &saved",
            "discard pairs.next(); match &saved",
            conflict,
        ),
        ("if !keep", "pairs.at = 0; if !keep", conflict),
        ("if tail", "discard pairs.next(); if tail", conflict),
        ("pause();", "discard pairs.next(); pause();", conflict),
        ("-> Int needs Suspend", "-> Int", "pause requires Suspend"),
        (
            "if view.len()",
            "if count == 0 { discard pairs.next(); discard view.len(); break; } if view.len()",
            conflict,
        ),
        ("self.at = i + 1;", "", "cursor progress for `at`"),
        (
            "self.at = i + 1;",
            "if data.len() > 255 { return Some(data); } self.at = i + 1;",
            "cursor progress for `at`",
        ),
        ("count += 1;", "pairs.at = 0; count += 1;", "reset `at`"),
        (
            "fn scan",
            "fn escape(data: Bytes) -> Option<Bytes> from data {
                let mut pairs = Pairs { data, at: 0 };
                for view from pairs.next() { return Some(view); }
                None
            }
            fn scan",
            "borrowed bytes could escape their owner",
        ),
        (
            "impl Pairs",
            "trait Source { fn next(&mut self) -> Option<Bytes>; } impl Pairs",
            "a trait method cannot return a borrowed view",
        ),
    ] {
        let errors = rejected_edits(home, &file, &source.replace(old, new));
        assert!(errors.contains(reason), "{errors}");
    }
}

#[test]
fn value_cursor_rechecks_the_step_and_repeating_paths_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = "struct Cursor { left: usize }
        impl Cursor {
            fn next(&mut self) -> Option<u8> {
                if self.left == 0 { return None; }
                self.left -= 1;
                Some(0u8)
            }
        }
        fn reset(c: &mut Cursor) -> Unit { c.left = 3; }
        fn main(argv: &[Bytes]) -> Int {
            let mut cur = Cursor { left: 3 };
            for byte from cur.next() {
                if byte != 0u8 { cur.left = 3; break; }
            }
            0
        }";
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (old, new, reason) in [
        ("self.left -= 1;", "", "cursor progress for `left`"),
        (
            "return None;",
            "return Some(0u8);",
            "cursor progress for `left`",
        ),
        (
            "return None;",
            "self.left = 3; return Some(0u8);",
            "cursor progress for `left`",
        ),
        ("cur.left = 3; break;", "cur.left = 3;", "reset `left`"),
        (
            "if byte != 0u8",
            "reset(&mut cur); if byte != 0u8",
            "reset `left`",
        ),
        (
            "for byte from cur.next() {",
            "let alias = &mut cur; for byte from alias.next() { alias.left = 3;",
            "reset `left`",
        ),
        (
            "for byte",
            "let moved = move cur; for byte",
            "use of a moved struct",
        ),
        (
            "-> Option<u8> {",
            "-> Option<u8> needs Stall {",
            "requires Stall",
        ),
    ] {
        let errors = rejected_edits(home, &file, &source.replace(old, new));
        assert!(errors.contains(reason), "{errors}");
    }
}

#[test]
fn prefix_cursor_rechecks_progress_and_loans_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/prefix-cursor.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    for (old, new, reason) in [
        ("self.left -= 1;", "", "cursor progress for `left`"),
        (
            "self.left == 0",
            "self.left == 1",
            "subtraction stays nonnegative",
        ),
        (
            "if byte == 0u8",
            "first.left = limit; if byte == 0u8",
            "reset `left`",
        ),
        (
            "Prefix { inner: move cur, left: limit }",
            "let first = Prefix { inner: move cur, left: limit }; discard cur.at; move first",
            "use of a moved struct",
        ),
        (
            "impl Prefix {\n    fn next(&mut self)",
            "impl Prefix {\n    fn next(self only { &inner, &mut left })",
            "writing `inner` requires",
        ),
        (
            "let mut first = prefix(b\"abc\", 2);",
            "let mut first = prefix(b\"abc\", 2);
             let old = &first; discard first.inner.next(); discard old.left;",
            "conflicting borrow of the whole struct",
        ),
        (
            "let mut first = prefix(b\"abc\", 2);",
            "let mut buf = [1u8; 3]; let mut first = prefix(&buf[0..3], 2); buf[0] = 2u8;",
            "invalidate borrowed bytes",
        ),
    ] {
        let errors = rejected_edits(home, &file, &source.replace(old, new));
        assert!(errors.contains(reason), "{errors}");
    }
}

#[test]
fn loop_progress_preserves_the_target_across_steps_and_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/loop-progress-target.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let warm = trace(home, &file);
    assert!(
        warm.contains("reuse arithmetic(seek)") && warm.contains("reuse arithmetic(align)"),
        "{warm}"
    );
    for (edit, guard) in [
        (
            include_str!("programs/loop-progress-target-stalled.alu").to_owned(),
            "i != target",
        ),
        (
            source.replace("i < line.len() { i += 1", "i < line.len() { i += 0"),
            "!(line.len() == i)",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(
            diagnostic.contains("cannot prove loop progress") && diagnostic.contains(guard),
            "{diagnostic}"
        );
    }
    fs::write(
        &file,
        source.replace("i != target", "i < target || i > target"),
    )
    .unwrap();
    let run = invoke(home, &file, "run", &[]);
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run, invoke(&home.join("clean"), &file, "run", &[]));
}

#[test]
fn mutual_tail_reuses_local_proofs_but_follows_edited_destinations_and_sites() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/mutual-tail-redirect.alu");
    let cycle = include_str!("programs/mutual-tail-redirect-cycle.alu");
    fs::write(&file, source).unwrap();
    assert_eq!(trace(home, &file).matches("rerun arithmetic").count(), 3);
    let prefix = "fn unrelated() -> Bool { false }\n\n";
    let edited = format!("{prefix}{cycle}");
    fs::write(&file, &edited).unwrap();
    let output = invoke(home, &file, "check", &["--trace"]);
    let log = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{log}");
    assert_eq!(log.matches("reuse arithmetic").count(), 3, "{log}");
    let diagnostic = rejected_edits(home, &file, &edited);
    assert_eq!(diagnostic.matches("recursive calls decrease").count(), 2);
    assert!(diagnostic.contains("relay(n, skip)") && diagnostic.contains("start(n, skip)"));
    assert!(!diagnostic.contains("step(n - 1, skip)"));
    fs::write(&file, format!("{prefix}{source}")).unwrap();
    assert_eq!(trace(home, &file).matches("reuse arithmetic").count(), 3);
    let result = invoke(home, &file, "run", &[]);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result, invoke(&home.join("fresh"), &file, "run", &[]));
}

#[test]
fn finish_recovery_checks_each_owner_before_and_after_generic_forwarding() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let src = include_str!("programs/finish-recovery-buffer.alu");
    fs::write(&file, src).unwrap();
    trace(home, &file);
    for args in [&[][..], &["busy"][..]] {
        let run = invoke(home, &file, "run", args);
        assert_eq!(run, invoke(&home.join("clean"), &file, "run", args));
        assert_eq!(run.stdout, b"saved\n");
        assert_eq!(run.status.code(), Some(if args.is_empty() { 0 } else { 3 }));
    }
    for (edit, reason) in [
        (
            include_str!("programs/finish-recovery-buffer-lost.alu").to_owned(),
            "cannot discard the returned Buffer",
        ),
        (
            include_str!("programs/finish-recovery-buffer-brand.alu").to_owned(),
            "same allocator identity",
        ),
        (
            src.replace("Cleanup(data, pending)", "Cleanup(data, _)"),
            "cannot discard the retry pair",
        ),
        (
            src.replace("let observed =", "discard move result; let observed ="),
            "both Buffer and PendingClose",
        ),
        (
            src.replace(
                "forward(alloc, Ok(move data))",
                "let extra = snapshot(alloc); forward(alloc, Ok(move extra))",
            ),
            "expected Buffer, found Result<Buffer",
        ),
        (
            src.replace("FinishError<Buffer<A>", "FinishError<String<A>"),
            "cleanup owner must match the work type",
        ),
        (
            src.replace("defer Buffer.free(move data, alloc);", ""),
            "Buffer.free",
        ),
        (
            src.replace("if retry(Err(move pending), alloc)", "if true"),
            "releasing or transferring field",
        ),
        (
            src.replace(
                "Cleanup(data, _)) => busy && data.len() == 5",
                "Cleanup(data, _)) => { Buffer.free(move data, alloc); true }",
            ),
            "borrow",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn recovery_storage_checks_success_and_failure_owners_across_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/recovery-storage.alu");
    for program in [
        source.to_owned(),
        source.replace("Buffer", "String").replace(
            "appendGrowing(&mut buffer, b\"data\", alloc)",
            "buffer.appendGrowing(\"data\", alloc)",
        ),
    ] {
        fs::write(&file, &program).unwrap();
        trace(home, &file);
        for (args, code) in [(&[][..], 0), (&["busy"][..], 2)] {
            let run = invoke(home, &file, "run", args);
            assert_eq!(run, invoke(&home.join("clean"), &file, "run", args));
            assert_eq!(run.status.code(), Some(code));
            let exe = home.join("detach");
            let build = invoke(home, &file, "build", &["-o", exe.to_str().unwrap()]);
            assert!(build.status.success(), "{build:?}");
            assert_eq!(run, Command::new(exe).args(args).output().unwrap());
        }
    }
    for (edit, reason) in [
        (
            include_str!("programs/recovery-storage-lost.alu").to_owned(),
            "cannot discard the returned Buffer",
        ),
        (
            include_str!("programs/recovery-storage-brand.alu").to_owned(),
            "same allocator identity",
        ),
        (
            source.replace(
                "let count = match &result",
                "discard move result; let count = match &result",
            ),
            "Buffer or Store",
        ),
        (
            source.replace("Err((returned, reason))", "Err((_, reason))"),
            "cannot discard the cleanup owner",
        ),
        (
            source.replace("defer Buffer.free(move data, alloc);", ""),
            "without Buffer.free",
        ),
        (
            source.replace(
                "Ok(data) => data.len()",
                "Ok(data) => { Buffer.free(move data, alloc); 4 }",
            ),
            "borrow",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}

#[test]
fn inline_finish_distinguishes_caller_and_callee_allocator_slots() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    fs::create_dir(home.join("support")).unwrap();
    fs::write(
        home.join("support/database.alu"),
        include_str!("programs/support/database.alu"),
    )
    .unwrap();
    let wrong = include_str!("programs/inline-finish-wrong.alu");
    let good = wrong
        .replace("wrong<S, T>", "wrong<S>")
        .replace("ticket: PendingClose<T>", "ticket: PendingClose<S>");
    fs::write(&file, &good).unwrap();
    trace(home, &file);
    for (source, reason) in [
        (wrong.to_owned(), "expected S, found T"),
        (
            wrong.replace("wrong<S, T>", "wrong<T, S>"),
            "expected S, found T",
        ),
        (
            good.replace("move data, (move ticket", "move ticket, (move data"),
            "expected Buffer, found PendingClose",
        ),
        (
            good.replace("move data, (move ticket", "move data, (move data"),
            "expected PendingClose, found Buffer",
        ),
        (
            good.replace(
                "FinishError.Cleanup(move data, (move ticket, CloseError.Busy))",
                "FinishError.Work(Issue.Missing)",
            ),
            "cannot infer allocator identity",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &source);
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    let reordered = good
        .replace("keep<A>(", "keep<X, A>(unused: &mut Allocator<X>, ")
        .replace("wrong<S>(", "wrong<S>(extra: &mut Allocator<S>, ")
        .replace("keep(Err", "keep(extra, Err");
    fs::write(&file, reordered).unwrap();
    trace(home, &file);
    fs::write(&file, include_str!("programs/inline-finish.alu")).unwrap();
    trace(home, &file);
    let run = invoke(home, &file, "run", &[]);
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run, invoke(&home.join("clean"), &file, "run", &[]));
    assert_eq!(run.stdout, b"next\nsaved\n");
}

#[test]
fn allocator_parameter_reports_the_record_and_its_wrapped_argument() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let good = include_str!("programs/allocator-parameter.alu");
    let bad = include_str!("programs/allocator-parameter-wrapped.alu");
    for order in ["X, A", "A, X"] {
        fs::write(&file, good.replace("X, A", order)).unwrap();
        trace(home, &file);
        let run = invoke(home, &file, "run", &[]);
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run, invoke(&home.join("clean"), &file, "run", &[]));
        let edit = bad.replace("X, A", order);
        let diagnostic = rejected_edits(home, &file, &edit);
        assert!(
            diagnostic.contains("expected Row, found Result<Row, OutOfMemory>"),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("parameter `row` of `forward` requires the record by value"));
        assert!(diagnostic.contains("forward(extra, move result)"));
        assert!(diagnostic.contains(&format!("fn forward<{order}>")));
        assert!(!diagnostic.contains("allocator identity mismatch"));
    }
}

#[test]
fn selected_storage_preserves_both_allocator_parameters_before_projecting_views() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/selected-storage-views.alu");
    let bad = include_str!("programs/selected-storage-brand.alu");
    for choice in [
        "if first { &left.data } else { &right.data }",
        "if first { &right.data } else { &left.data }",
        "match first { true => &left.data, false => &right.data }",
    ] {
        let views = choice
            .replace("&left.data", "left.data.bytes()")
            .replace("&right.data", "right.data.bytes()");
        let valid = source.replace(
            "if first { left.data.bytes() } else { right.data.bytes() }",
            &views,
        );
        fs::write(&file, valid).unwrap();
        trace(home, &file);
        let run = invoke(home, &file, "run", &[]);
        let expected = if choice.starts_with("if first { &right") {
            "left\n"
        } else {
            "right\n"
        };
        assert_eq!(run.stdout, expected.as_bytes());
        assert_eq!(run, invoke(&home.join("clean"), &file, "run", &[]));
        let edit = bad.replace("if first { &left.data } else { &right.data }", choice);
        for (program, method) in [
            (&edit, ".bytes()"),
            (&edit.replace("Buffer", "String"), ".asStr()"),
        ] {
            let diagnostic = rejected_edits(home, &file, program);
            assert!(
                diagnostic.contains("different allocators") && diagnostic.contains(method),
                "{diagnostic}"
            );
        }
    }
}

#[test]
fn selected_storage_protects_the_address_and_each_derived_view() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/selected-storage-mut.alu");
    let text = include_str!("programs/selected-storage-mut-text.alu");
    let borrowed = include_str!("programs/selected-storage-mut-result.alu");
    let shared = borrowed.replace("&mut r.", "&r.");
    for program in [source, text, borrowed, &shared] {
        fs::write(&file, program).unwrap();
        trace(home, &file);
        for args in [&[][..], &["first"][..]] {
            let run = invoke(home, &file, "run", args);
            assert!(run.status.success(), "{run:?}");
            assert_eq!(run, invoke(&home.join("clean"), &file, "run", args));
        }
    }
    let conflict = rejected_edits(
        home,
        &file,
        include_str!("programs/selected-storage-mut-stale.alu"),
    );
    for label in [
        "borrow starts here",
        "p.*.clear()",
        "Stdout.line(part)",
        "this use still needs the bytes",
    ] {
        assert!(conflict.contains(label), "{conflict}");
    }
    let start = source.split_once("let line =").unwrap().0;
    let end = &source[source.find("let { left").unwrap()..];
    for (edit, reason) in [
        (
            include_str!("programs/selected-storage-mut-result-stale.alu")
                .replace("&mut r.", "&r."),
            "invalidate borrowed bytes",
        ),
        (
            include_str!("programs/selected-storage-mut-result-stale.alu").to_owned(),
            "invalidate borrowed bytes",
        ),
        (
            include_str!("programs/selected-storage-mut-hidden.alu").to_owned(),
            "name the same allocator",
        ),
        (
            format!("{start}row.left.clear(); p.*.clear(); {end}"),
            "conflicting borrow of field",
        ),
        (
            format!(
                "{start}let line = p.*.bytes(); row.left.clear(); discard Stdout.line(line); {end}"
            ),
            "invalidate borrowed bytes",
        ),
        (
            format!(
                "{start}let line = p.*.bytes(); let {{ left, right }} = move row; discard Stdout.line(line); Buffer.free(move left,alloc); Buffer.free(move right,alloc); 0 }}"
            ),
            "invalidate borrowed bytes",
        ),
        (
            text.replace("if first { &mut row.right }", "if first { &mut row.left }"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("p.*.clear()", "p.clear()"),
            "use `p.*.clear()`",
        ),
    ] {
        let error = rejected_edits(home, &file, &edit);
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn selected_storage_append_checks_both_loans_and_the_allocator_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/selected-storage-append.alu");
    let text = include_str!("programs/selected-storage-append-text.alu");
    let grow = include_str!("programs/selected-storage-return.alu");
    for program in [source, text, grow] {
        fs::write(&file, program).unwrap();
        trace(home, &file);
    }
    for (edit, reason) in [
        (
            source.replace("src.*.bytes()", "dst.*.bytes()"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("src.*.bytes()", "row.left.bytes()"),
            "conflicting borrow of field",
        ),
        (
            source.replace("let src =", "row.left.clear(); let src ="),
            "conflicting borrow of field",
        ),
        (
            source
                .replace("let src =", "let old = dst.*.bytes(); let src =")
                .replace("src.*.clear();", "discard Stdout.line(old); src.*.clear();"),
            "invalidate borrowed bytes",
        ),
        (
            source.replacen(
                "&mut row.left } else { &mut row.right",
                "&row.left } else { &row.right",
                1,
            ),
            "cannot write through a shared field reference",
        ),
        (
            text.replace("appendGrowing(\"old\"", "appendGrowing(p.*.asStr()"),
            "invalidate borrowed bytes",
        ),
        (
            grow.split_once("fn main")
                .unwrap()
                .0
                .replace("update<S>", "update<S, T>")
                .replace("Allocator<S>", "Allocator<T>")
                .replace("Alloc<S>, Free<S>", "Alloc<T>, Free<T>"),
            "allocator identity mismatch: expected S, found T",
        ),
        (
            grow.replace("from { row.left, row.right }", "from row.left"),
            "`row.right` is outside the declared return sources",
        ),
        (
            grow.replace(
                "discard Stdout.line(line);",
                "row.right.clear(); discard Stdout.line(line);",
            ),
            "invalidate borrowed bytes",
        ),
        (
            grow.replace(
                "    dst.*.bytes()",
                "    let old = dst.*.bytes(); dst.*.clear(); old",
            ),
            "invalidate borrowed bytes",
        ),
        (
            grow.replace("Pair<S> only", "Pair only"),
            "growth requires a named allocator identity",
        ),
        (
            grow.replace(", Free<S>", ""),
            "appendGrowing requires Free<S>",
        ),
    ] {
        let error = rejected_edits(home, &file, &edit);
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn ownership_model_restores_legal_reads_and_transfers_after_rejected_edits() {
    let borrowed = include_str!("programs/selected-storage-loop.alu");
    let finish = include_str!("programs/finish-split.alu");
    let ranges = include_str!("programs/adjacent-write.alu");
    let arena = include_str!("programs/arena-swap.alu");
    let files = include_str!("programs/grant-transfer.alu");
    let handler = include_str!("programs/handler-cleanup.alu");
    let branch = include_str!("programs/branch-owner.alu");
    let fields = include_str!("programs/selected-storage.alu");
    let pair = include_str!("programs/buffer-pair.alu");
    let handoff = include_str!("programs/handoff.alu");
    let recovery = include_str!("programs/recovery-value.alu");
    let renewal =
        "use alloc::*; fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int needs Free<A> {
        let mut buffer: Buffer<A> = Buffer.empty();
        let mut i = 0;
        while i < 2 { let line = buffer.bytes(); discard line.len(); buffer.clear(); i += 1; }
        Buffer.free(move buffer, alloc);
        0
    }";
    for (good, bad, reason, status) in [
        (
            renewal,
            renewal
                .replace("let line = buffer.bytes();", "")
                .replace("while i", "let line = buffer.bytes(); while i"),
            "invalidate borrowed bytes",
            0,
        ),
        (
            recovery,
            recovery
                .replace("let written = (move outcome)?;", "")
                .replace(
                    "let observed",
                    "let written = (move outcome)?; let observed",
                ),
            "use of a moved result",
            0,
        ),
        (
            branch,
            branch.replace("b.bytes()", "a.bytes()"),
            "use of a released buffer or moved buffer",
            0,
        ),
        (
            branch,
            branch.replace("return ();", ""),
            "buffer ownership differs across paths",
            0,
        ),
        (
            branch,
            branch.replace("            a.bytes()", "            &part[0..1]"),
            "borrowed bytes would outlive the array in this branch",
            0,
        ),
        (
            fields,
            fields.replace("row.right.clear()", "row.left.clear()"),
            "invalidate borrowed bytes",
            0,
        ),
        (
            pair,
            pair.replace("    defer Buffer.free(move right, alloc);", ""),
            "without Buffer.free",
            0,
        ),
        (
            handoff,
            handoff.replace(
                "if transfer",
                "let other: Buffer<A> = Buffer.empty(); if transfer",
            ),
            "permanent handoff",
            134,
        ),
        (
            handler,
            handler.replace("notify(mark);", "discard flag[0]; notify(mark);"),
            "already mutably borrowed",
            0,
        ),
        (
            files,
            files.replace(
                "Err(Combined.Cleanup(_, _)) => 3,",
                "Err(Combined.Cleanup(_, _)) => -> Int { discard AppendFile.close(move file); 3 },",
            ),
            "closed or moved file",
            1,
        ),
        (
            arena,
            arena.replace("through(marker.bytes(), view)", "through(a.bytes(), view)"),
            "invalidate borrowed bytes",
            0,
        ),
        (
            borrowed,
            borrowed
                .replace("discard Stdout.line(part);", "")
                .replace("i +=", "discard Stdout.line(part); i +="),
            "invalidate borrowed bytes",
            0,
        ),
        (
            finish,
            finish.replace("consume(move saved, alloc, 2)", "2"),
            "ownership differs across paths",
            2,
        ),
        (
            ranges,
            ranges.replace("data[2] =", "data[3] ="),
            "ranges are disjoint",
            0,
        ),
    ] {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("source.alu");
        if good == recovery {
            fs::create_dir(home.path().join("support")).unwrap();
            fs::write(
                home.path().join("support/database.alu"),
                include_str!("programs/support/database.alu"),
            )
            .unwrap();
        }
        let exe = home.path().join("program");
        let build_args = ["-o", exe.to_str().unwrap()];
        let cold = |cmd, args: &[&str]| {
            let empty = tempfile::tempdir().unwrap();
            invoke(empty.path(), &file, cmd, args)
        };
        let legal = || {
            fs::write(&file, good).unwrap();
            let check = invoke(home.path(), &file, "check", &[]);
            assert!(check.status.success(), "{check:?}");
            assert_eq!(check, cold("check", &[]));
            let args = ["x", "y"];
            let run = invoke(home.path(), &file, "run", &args);
            assert!(
                run.status.code() == Some(status) && run.stderr.is_empty(),
                "{run:?}"
            );
            assert_eq!(run, cold("run", &args));
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            for warm in [true, false] {
                let build = if warm {
                    invoke(home.path(), &file, "build", &build_args)
                } else {
                    cold("build", &build_args)
                };
                assert!(build.status.success(), "{build:?}");
                assert_eq!(run, Command::new(&exe).args(args).output().unwrap());
                fs::remove_file(&exe).unwrap();
            }
            run
        };
        let before = legal();
        if good == ranges {
            let hits = trace(home.path(), &file);
            assert!(
                hits.contains("reuse borrow(update)") && hits.contains("reuse arithmetic(update)"),
                "{hits}"
            );
        }
        let warm = rejected_edits(home.path(), &file, &bad);
        assert!(warm.contains(reason), "{warm}");
        for (verb, args) in [("check", &[][..]), ("run", &[]), ("build", &build_args)] {
            let out = cold(verb, args);
            assert_eq!(out.status.code(), Some(2), "{out:?}");
            assert!(out.stdout.is_empty() && !exe.exists());
            assert_eq!(out.stderr, warm.as_bytes(), "{verb} after {reason}");
        }
        assert_eq!(before, legal());
    }
}

#[test]
fn definition_addresses_follow_the_pilot_across_edits_and_clean_builds() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("grep.alu");
    let addresses = |home: &Path, source: &str| {
        fs::write(&file, source).unwrap();
        trace(home, &file)
            .lines()
            .filter_map(|line| {
                let (name, hash) = line.strip_prefix("definition ")?.split_once(" v1:")?;
                Some((name.to_owned(), blake3::Hash::from_hex(hash).unwrap()))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let original = addresses(dir.path(), PILOT);
    assert_eq!(original.len(), 8);
    let prefix = PILOT.replace("start <=", "start == 0 && start <=");
    let changed = addresses(dir.path(), &prefix);
    for (name, key) in &original {
        assert_eq!(
            *key == changed[name],
            matches!(
                name.as_str(),
                "fail" | "StandardInput.read" | "Terminal.line"
            ),
            "{name}"
        );
    }
    assert_eq!(
        changed,
        addresses(tempfile::tempdir().unwrap().path(), &prefix)
    );
    assert_eq!(original, addresses(dir.path(), PILOT));
}

#[test]
fn comptime_matches_follow_dependencies_inputs_and_rebuilds() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/comptime.alu")
        .replace("comptime matches(", "comptime saved(")
        + "\nfn saved(a: Bytes, b: Bytes) -> Bool { matches(a, b) }";
    let check = |src: &str, action: &str, expected: &[u8]| {
        fs::write(&file, src).unwrap();
        let log = trace(home, &file);
        assert!(log.contains(&format!("{action} comptime(saved)")), "{log}");
        let fresh = tempfile::tempdir().unwrap();
        let output = invoke(home, &file, "run", &[]);
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        assert_eq!(output.stdout, expected);
        assert_eq!(output, invoke(fresh.path(), &file, "run", &[]));
        let ir = invoke(home, &file, "dump-ir", &[]);
        let ir = String::from_utf8(ir.stdout).unwrap();
        let main = ir
            .split("\nfn ")
            .find(|body| body.starts_with("main#"))
            .unwrap();
        assert_eq!(main.matches("call ").count(), 1, "{main}");
        assert!(!main.contains("call saved#"), "{main}");
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            let exe = home.join("matcher");
            let build = invoke(home, &file, "build", &["-o", exe.to_str().unwrap()]);
            assert!(build.status.success(), "{build:?}");
            assert_eq!(output, Command::new(exe).output().unwrap());
        }
    };
    check(&source, "evaluate", b"match\n");
    check(
        &source
            .replace("matches", "accepts")
            .replace("pattern", "needle"),
        "reuse",
        b"match\n",
    );
    check(
        &source.replace("start <=", "start == 0 && start <="),
        "evaluate",
        b"",
    );
    check(&source.replace("bark", "tree"), "evaluate", b"");
    check(&source, "reuse", b"match\n");
}

#[test]
fn comptime_rejects_unknown_inputs_effects_and_excess_work_in_every_command() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/comptime.alu");
    fs::write(&file, source).unwrap();
    trace(home, &file);
    let line = include_str!("../examples/line.alu");
    for (bad, reason, site) in [
        (
            source.replace("comptime matches(b\"bark\"", "comptime matches(argv[1]"),
            "literal argument",
            "argv[1]",
        ),
        (
            format!("{line}\nfn unused() -> Bool {{ comptime report(b\"bark\", b\"ark\") }}"),
            "requires Output",
            "comptime report",
        ),
        (
            format!("{line}\nfn unused() -> Bool {{ comptime report(b\"oak\", b\"ark\") }}"),
            "requires Output",
            "comptime report",
        ),
        (
            include_str!("programs/countdown.alu")
                .replace("if alternate(100001", "if comptime alternate(100001"),
            "budget exhausted",
            "comptime alternate",
        ),
        (
            source.replace("i < pattern.len()", "i <= pattern.len()"),
            "cannot prove the byte index",
            "pattern[i]",
        ),
    ] {
        let diagnostic = rejected_edits(home, &file, &bad);
        assert!(
            diagnostic.contains(reason) && diagnostic.contains(site),
            "{diagnostic}"
        );
    }
    fs::write(&file, source).unwrap();
    assert!(trace(home, &file).contains("reuse comptime(matches)"));
}

#[test]
fn comptime_folds_inner_calls_before_their_imported_callers() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("main.alu");
    let helper = home.join("helpers.alu");
    let source = r#"import "helpers.alu";
fn main(argv: &[Bytes]) -> Int {
    if comptime saved() { 0 } else { 1 }
}"#;
    fs::write(&file, source).unwrap();
    let library = "pub fn saved() -> Bool { comptime accept(true) }
fn accept(x: Bool) -> Bool { x }";
    for (body, status) in [
        (library.to_owned(), 0),
        (library.replace("{ x }", "{ !x }"), 1),
    ] {
        fs::write(&helper, body).unwrap();
        let log = trace(home, &file);
        assert!(
            log.contains("evaluate comptime(accept)") && log.contains("evaluate comptime(saved)"),
            "{log}"
        );
        let run = invoke(home, &file, "run", &[]);
        assert_eq!(run.status.code(), Some(status), "{run:?}");
        let c = invoke(home, &file, "dump-c", &[]);
        assert!(c.status.success(), "{c:?}");
        let text = String::from_utf8(c.stdout).unwrap();
        assert!(
            !text.contains("// saved at") && !text.contains("// accept at"),
            "{text}"
        );
    }
    let diagnostic = rejected_edits(home, &file, &source.replace("saved()", "accept(true)"));
    assert!(diagnostic.contains("private"), "{diagnostic}");
}

#[test]
fn record_arenas_erase_parameter_order_and_recheck_field_provenance() {
    let source = include_str!("programs/record-arenas.alu");
    let reversed = source
        .replace("struct Parcel<A, B>", "struct Parcel<B, A>")
        .replace("Parcel<X, Y>", "Parcel<Y, X>");
    compare_erased_names(
        source,
        &reversed,
        &reversed.replace("Parcel<Y, X>", "Parcel<X, Y>"),
        "allocator identity mismatch",
    );
}

#[test]
fn if_let_rechecks_the_guard_and_the_scope_after_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/if-let.alu");
    let direct = source.replace(
        "if let Ok(i) = &index && i < data.len() { data[i] } else { 0u8 }",
        "match &index { Ok(i) => { if i < data.len() { data[i] } else { 0u8 } }, Err(_) => 0u8 }",
    );
    fs::write(&file, direct).unwrap();
    let expected = invoke(home, &file, "run", &["x", "x"]);
    assert_eq!(expected.stdout, b"A\nB\nhit\n");
    for (from, to, reason) in [
        (" && i < data.len()", "", "cannot prove the byte index"),
        ("else { 0u8 }", "else { data[i] }", "unknown variable `i`"),
    ] {
        fs::write(&file, source).unwrap();
        assert_eq!(invoke(home, &file, "run", &["x", "x"]), expected);
        let diagnostic = rejected_edits(home, &file, &source.replace(from, to));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
    fs::write(&file, source.replace("i == 3", "i == 4")).unwrap();
    let edited = invoke(home, &file, "run", &["x", "x"]);
    assert_eq!(edited.stdout, b"A\nB\nC\nD\nmiss\n");
}

#[test]
fn if_let_option_rechecks_borrows_and_moves_after_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("source.alu");
    let source = include_str!("programs/if-let-option.alu");
    for (from, to, reason) in [
        ("&saved", "saved", "use &name"),
        ("move saved", "saved", "move name"),
        ("move saved", "&saved", "move name"),
        (
            "if seen",
            "if let Some(x) = &saved { return 4; } if seen",
            "moved Option",
        ),
        (
            "if value ==",
            "if let Some(x) = &saved { return 4; } if value ==",
            "moved Option",
        ),
        (" && data.len() > 0", "", "cannot prove the byte index"),
    ] {
        fs::write(&file, source).unwrap();
        let run = invoke(home, &file, "run", &[]);
        assert!(run.status.success(), "{run:?}");
        let diagnostic = rejected_edits(home, &file, &source.replacen(from, to, 1));
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}
