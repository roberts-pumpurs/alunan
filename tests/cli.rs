use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn host_preserves_bytes_and_reports_match_status() {
    for (input, expected, code) in [
        (
            &b"oak\nbark\r\nark\0\xff\nark ark\nark"[..],
            &b"bark\r\nark\0\xff\nark ark\nark\n"[..],
            0,
        ),
        (b"quiet\n", b"", 1),
        (b"", b"", 1),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .args(["run", "examples/line.alu", "ark"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.code(), Some(code), "{:?}", result.stderr);
        assert_eq!(result.stdout, expected);
        assert!(result.stderr.is_empty());
    }
}

fn rejection(case: &str, source: &str) -> String {
    let path = std::env::temp_dir().join(format!("alunan-{}-{case}.alu", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let invoke = |verb: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alunan"));
        cmd.arg(verb).arg(&path);
        if verb == "run" {
            cmd.arg("ark");
        }
        if verb == "build" {
            cmd.arg("-o").arg(path.with_extension("exe"));
        }
        cmd.output().unwrap()
    };
    let check = invoke("check");
    let run = invoke("run");
    let build = invoke("build");
    std::fs::remove_file(path).unwrap();
    for result in [&check, &run, &build] {
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
    }
    assert_eq!(check.stderr, run.stderr);
    assert_eq!(check.stderr, build.stderr);
    String::from_utf8(check.stderr).unwrap()
}

#[test]
fn products_need_proof_at_each_operation_in_the_operand_width() {
    for (expr, width) in [
        ("16u8 * 16u8", "u8"),
        ("65536u32 * 65536u32", "u32"),
        ("9223372036854775808u64 * 2", "u64"),
        ("18446744073709551615 * 2 * 0", "usize"),
        ("n * 2", "usize"),
    ] {
        let code = format!("fn f(n: usize) -> {width} {{ {expr} }}");
        let diagnostic = rejection("product", &code);
        assert!(
            diagnostic.contains(&format!("cannot prove the product fits {width}")),
            "{diagnostic}"
        );
    }
    assert!(
        rejection("product-types", "fn f() -> u32 { 3u32 * 4u64 }")
            .contains("expected u32, found u64")
    );
    assert!(
        rejection("product-float", "fn f() -> Float { 1.0 * 2.0 }")
            .contains("requires unsigned operands")
    );
}

#[test]
fn product_uses_target_usize_even_when_cross_compiling() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("width.alu");
    std::fs::write(&input, "fn area() -> usize { 65536 * 65536 }").unwrap();
    let check = |target| {
        Command::new(env!("CARGO_BIN_EXE_alunan"))
            .args(["check", "--target", target])
            .arg(&input)
            .output()
            .unwrap()
    };
    assert!(check("aarch64-unknown-linux-gnu").status.success());
    let narrow = check("wasm32-wasip2");
    assert_eq!(narrow.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&narrow.stderr).contains("cannot prove the product fits usize")
    );
}

#[test]
fn division_requires_a_current_proof_of_a_nonzero_divisor() {
    for source in [
        "fn f(n: usize) -> usize { n / 0 }",
        "fn f(n: usize) -> usize { 0 % n }",
        "fn f(n: usize) -> usize { 1 / (n % 3) }",
        "fn f(data: Bytes, i: usize) -> u8 { data[i % data.len()] }",
        "fn f(n: usize) -> usize {
            let mut d = n;
            if d == 0 { return 0; }
            d -= 1;
            n / d
        }",
    ] {
        let diagnostic = rejection("divisor", source);
        assert!(
            diagnostic.contains("cannot prove the divisor is nonzero"),
            "{diagnostic}"
        );
    }
}

#[test]
fn division_requires_matching_unsigned_types() {
    assert!(
        rejection("float-div", "fn f() -> Float { 1.0 / 2.0 }")
            .contains("requires unsigned operands")
    );
    assert!(
        rejection("mixed-rem", "fn f() -> u8 { 1u8 % 1u32 }").contains("expected u8, found u32")
    );
}

#[test]
fn check_and_run_reject_the_same_write_before_execution() {
    let diagnostic = rejection(
        "undeclared",
        "// café\nfn report(a: Bytes,b: Bytes) -> Result<Bool,WriteError> { Output.line(a)?; Ok(true) }\neffect Output { fn line(bytes: Bytes) -> Result<Unit,WriteError>; }",
    );
    assert!(diagnostic.contains("Output.line requires Output"));
    assert!(diagnostic.contains("report does not declare Output"));
    assert!(diagnostic.contains(".alu:2:"));
}

#[test]
fn both_commands_report_all_recovered_errors() {
    let source = "fn report(a: Bytes, b: Bytes) -> Result<Bool, WriteError> needs Stdout {
        let n = ;
        let m = ;
        Stdout.line(a)?;
        Ok(true)
    }
    fn helper() -> Bool { true ☃ }";
    let diagnostic = rejection("recovery", source);
    assert_eq!(diagnostic.matches("expected an expression").count(), 2);
    assert!(diagnostic.contains("unsupported character `☃`"));
    for line in [2, 3, 7] {
        assert!(diagnostic.contains(&format!(".alu:{line}:")));
    }
}

#[test]
fn both_commands_show_the_conflict_and_the_handler_borrow() {
    let source = "
        effect Read { fn at(i: usize) -> usize; }
        handler Table(size: &mut usize) implements Read {
            fn at(i: usize) -> usize { size }
        }
        fn exercise(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            let mut n = 0;
            let x = handle Read.at(n)
                with Table(&mut n);
            Ok(x == 0)
        }";
    let diagnostic = rejection("borrow", source);
    assert!(diagnostic.contains("`n` is already mutably borrowed"));
    assert!(diagnostic.contains("Read.at(n)"));
    assert!(diagnostic.contains("Table(&mut n)"));
}

#[test]
fn streaming_main_reassembles_a_match_across_the_read_boundary() {
    let mut input = vec![b'x'; 8191];
    input.extend_from_slice(b"ark\0\xff\nquiet\nbark");
    let mut child = Command::new(env!("CARGO_BIN_EXE_alunan"))
        .args(["run", "examples/stream.alu", "ark"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(0), "{:?}", result.stderr);
    let mut expected = vec![b'x'; 8191];
    expected.extend_from_slice(b"ark\0\xff\nbark\n");
    assert_eq!(result.stdout, expected);
    assert!(result.stderr.is_empty());
}

#[test]
fn check_and_run_reject_an_unprotected_allocation_error() {
    let source = "fn exercise<A>(pattern: Bytes, a: &mut Allocator<A>)
        -> Result<Bool, OutOfMemory> needs Alloc<A>, Free<A> {
        let mut b: Buffer<A> = Buffer.empty();
        appendGrowing(&mut b, pattern, a)?;
        Buffer.free(move b, a);
        Ok(true)
    }";
    let diagnostic = rejection("missing-cleanup", source);
    assert!(diagnostic.contains("without Buffer.free"));
    assert!(diagnostic.contains("owner created here"));
    assert!(diagnostic.contains("appendGrowing"));
}

#[test]
fn match_ownership_reports_the_origin_exclusive_borrow_and_stale_use() {
    let message = rejection(
        "borrow-result",
        include_str!("programs/borrow-result-stale.alu"),
    );
    for text in [
        "invalidate borrowed bytes",
        "data.bytes()",
        "&mut result",
        "Stdout.line(view)",
    ] {
        assert!(message.contains(text), "{message}");
    }
}

#[test]
fn overlapping_guards_show_the_numeric_witness_and_last_use() {
    let message = rejection(
        "numeric-guards",
        include_str!("programs/overlapping-guards.alu"),
    );
    for text in [
        "guards overlap",
        "index = ",
        "mid = ",
        "lower = ",
        "guard is true",
        "Stdout.line(part)",
    ] {
        assert!(message.contains(text), "{message}");
    }
}

#[test]
fn suspension_effects_follow_the_installed_handler_to_its_contract() {
    let diagnostic = rejection("suspension", include_str!("programs/hidden-suspension.alu"));
    for note in [
        "main does not declare Suspend",
        "Writer.record requires Suspend",
        "helper requires Suspend here",
        "write requires Suspend here",
        "this signature allows suspension",
    ] {
        assert!(diagnostic.contains(note), "{diagnostic}");
    }
}

#[test]
fn callback_effects_mark_the_argument_that_requires_a_writer() {
    let message = rejection(
        "hidden-callback",
        include_str!("programs/hidden-callback.alu"),
    );
    for text in [
        "print requires Stdout",
        "scan(print)",
        "main does not declare Stdout",
    ] {
        assert!(message.contains(text), "{message}");
    }
}

#[test]
fn countdown_rejects_an_unchanged_recursive_argument_even_with_stall() {
    let message = rejection("countdown", include_str!("programs/repeated-state.alu"));
    assert!(message.contains("recursive calls decrease"), "{message}");
    assert!(message.contains("spin(n)"), "{message}");
}

#[test]
fn abort_permission_is_checked_before_callback_dispatch() {
    let diagnostic = rejection("hidden-abort", include_str!("programs/hidden-abort.alu"));
    assert!(diagnostic.contains("stop requires Abort"));
    assert!(diagnostic.contains("main does not declare Abort"));
}

#[test]
fn nested_result_requires_a_second_marker_to_reach_the_scalar() {
    let message = rejection(
        "nested-result",
        include_str!("programs/nested-result-missing-marker.alu"),
    );
    assert!(
        message.contains(
            "expected Result<u8, BoundsError>, found Result<Result<u8, BoundsError>, BoundsError>"
        ),
        "{message}"
    );
}

#[test]
fn nested_result_outer_success_proves_nothing_about_a_checked_sum() {
    let source = include_str!("programs/nested-overflow.alu");
    for (case, line) in [
        ("marker", "let inner = (move outer)?; discard move inner;"),
        (
            "pattern",
            "discard match move outer { Ok(inner) => move inner, Err(_: BoundsError) => checkedAdd(0, 0) };",
        ),
    ] {
        let src = source.replace("let inner = (move outer)?;\n    discard move inner;", line);
        let message = rejection(case, &src);
        assert!(
            message.contains("index") && message.contains("b\"\"[0]"),
            "{message}"
        );
    }
}

#[test]
fn panic_recovery_identifies_the_call_and_the_owner_it_would_lose() {
    let leak = rejection("panic-leak", include_str!("programs/panic-leak.alu"));
    for text in [
        "without Buffer.free",
        "owner created here",
        "with CatchPanic)?",
    ] {
        assert!(leak.contains(text), "{leak}");
    }
    let missing = rejection("panic-forward", include_str!("programs/panic-forward.alu"));
    for text in ["validate can panic", "add `?`", "Panic declared here"] {
        assert!(missing.contains(text), "{missing}");
    }
}

#[test]
fn enum_error_diagnostics_identify_the_uncovered_variant() {
    let source = include_str!("programs/enum-missing.alu");
    let message = rejection("enum-missing", source);
    assert!(
        message.contains("missing match arm for Err(PatternError.Newline)"),
        "{message}"
    );
    let narrow = source.replace("PatternError | ConfigError", "ConfigError");
    let message = rejection("enum-narrow", &narrow);
    assert!(
        message.contains("cannot propagate PatternError"),
        "{message}"
    );
}

#[test]
fn typed_raise_needs_the_exact_catch_in_every_command() {
    let message = rejection("raise-wrong", include_str!("programs/raise-wrong.alu"));
    assert!(
        message.contains("requires Catch<PatternError> here"),
        "{message}"
    );
    assert!(message.contains("this effect can escape"), "{message}");
}

#[test]
fn callback_exit_checks_the_generic_body_before_any_instantiation() {
    let diagnostic = rejection(
        "callback-leak",
        include_str!("programs/callback-skips-free.alu"),
    );
    for note in [
        "owner acquired here",
        "a callback can raise",
        "check(buffer.bytes())?",
        "a raise skips this release",
    ] {
        assert!(diagnostic.contains(note), "{diagnostic}");
    }
}

#[test]
fn contract_diagnostics_cover_each_unused_caller_and_each_failed_return() {
    let source = include_str!("programs/contract-returns.alu");
    let message = rejection("contract-returns", source);
    assert_eq!(
        message.matches("cannot prove the read count").count(),
        2,
        "{message}"
    );
    assert_eq!(message.matches("this declaration promises").count(), 2);
    assert_eq!(message.matches("cannot prove the byte index").count(), 2);
    let mut last = 0;
    for site in ["Ok(1)", "Ok(2)", "line[0]", "line[1]"] {
        let start = message.find(site).unwrap();
        assert!(start > last);
        last = start;
    }
    let missing = "fn changed() -> Unit needs Stdout {}
        fn first() -> Unit { changed(); }
        fn second() -> Unit { changed(); }";
    let message = rejection("contract-effect", missing);
    assert_eq!(message.matches("changed requires Stdout").count(), 2);
    for caller in ["first", "second"] {
        assert!(message.contains(&format!("{caller} does not declare Stdout")));
    }
}

#[test]
fn handoff_rejects_deferred_cleanup_at_the_call_and_loop() {
    let source = include_str!("programs/handoff-leak.alu");
    let direct = source
        .replace("defer Buffer.free(move pending, alloc);", "")
        .replace(
            "if background { pump(); }",
            "if background { pump(); } Buffer.free(move pending, alloc);",
        );
    let event = source
        .replace(
            "-> Unit needs Events, Free<A>, Stall",
            "-> Never needs Events, Free<A>",
        )
        .replace(
            "if background { pump(); }",
            "loop { Events.processNext(); }",
        );
    for (name, src, site) in [
        ("handoff-defer", source, "pump();"),
        ("handoff-late", &direct, "pump();"),
        ("handoff-loop", &event, "loop { Events.processNext(); }"),
    ] {
        let diagnostic = rejection(name, src);
        for text in [
            "free or transfer",
            "permanent handoff",
            "owner acquired here",
            "Buffer.empty()",
            site,
        ] {
            assert!(diagnostic.contains(text), "{diagnostic}");
        }
    }
}

#[test]
fn callback_bound_points_to_the_argument_the_bound_and_the_escaping_effect() {
    let source = include_str!("programs/callback-bound-panic.alu");
    for (name, effect) in [("panic", "Panic"), ("raise", "Raise<WriteError>")] {
        let src = source.replace("needs Panic", &format!("needs {effect}"));
        let src = if name == "raise" {
            src.replace("panic(PanicInfo(5))", "Raise.raise(WriteError.BrokenPipe)")
        } else {
            src
        };
        let message = rejection(name, &src);
        for text in [
            "send(write)",
            "E: NoRaise",
            "violates NoRaise",
            "handle this effect inside the callback",
            effect,
        ] {
            assert!(message.contains(text), "{message}");
        }
    }
    let missing = rejection("missing-bound", &source.replace(": NoRaise", ""));
    assert!(missing.contains("declare `E: NoRaise`"), "{missing}");
}

#[test]
fn disjoint_writes_preserve_the_first_conflict_across_a_safe_write() {
    let source = include_str!("programs/overlapping-write.alu");
    let message = rejection("overlap", source);
    for text in [
        "cannot prove the byte ranges are disjoint",
        "data[3]",
        "borrow starts here",
        "last.len()",
        "this use still needs the bytes",
    ] {
        assert!(message.contains(text), "{message}");
    }
}

#[test]
fn bytes_arguments_distinguish_arrays_from_existing_views() {
    for (ty, message) in [
        ("&mut [u8]", "pass a slice such as `&state[0..state.len()]`"),
        ("Bytes", "`state` is already Bytes, pass it without `&`"),
        ("Int", "expected Bytes, found Int"),
    ] {
        let source = format!(
            "fn ready(bytes: Bytes) -> Bool {{ bytes.len() == 0 }}
             fn caller(state: {ty}) -> Bool {{ ready(&state) }}"
        );
        let diagnostic = rejection("borrowed-argument", &source);
        assert!(diagnostic.contains(message), "{diagnostic}");
    }
}

#[test]
fn mutable_slices_report_both_ranges_and_the_call() {
    let source = include_str!("programs/split-overlap.alu");
    let message = rejection("split-overlap", source);
    for text in [
        "&mut data[0..3]",
        "&mut data[2..5]",
        "borrow starts here",
        "this use still needs the bytes",
        "ranges are disjoint",
    ] {
        assert!(message.contains(text), "{message}");
    }
}

#[test]
fn byte_reference_conflict_marks_both_borrows_and_the_call() {
    let source = include_str!("programs/byte-alias.alu");
    let message = rejection("byte-alias", source);
    for text in [
        "&mut data[i]",
        "&data[j]",
        "borrow starts here",
        "replace(a, b)",
        "ranges are disjoint",
    ] {
        assert!(message.contains(text), "{message}");
    }
}

#[test]
fn byte_reference_ptr_requires_a_nonempty_view_at_the_borrow() {
    let source = include_str!("programs/empty-ptr.alu");
    let message = rejection("empty-ptr", source);
    assert!(
        message.contains("nonempty") && message.contains(".len() > 0"),
        "{message}"
    );
    assert!(message.contains("input.ptr.*"), "{message}");
}

#[test]
fn refinement_aliases_show_the_failed_argument_and_expanded_condition() {
    let message = rejection("count-index", include_str!("programs/count-index.alu"));
    for note in [
        "byteAt(line, line.len())",
        "IndexBelow(chunk.len()) requires n < chunk.len()",
        "bound defined here",
    ] {
        assert!(message.contains(note), "{message}");
    }
}

#[test]
fn reusable_indices_report_substitution_and_shorter_refills_in_every_command() {
    let source = include_str!("programs/reusable-indices.alu").replace("Ok(raw)", "Ok(0)");
    let message = rejection("wrong-offset", &source);
    assert!(
        message.contains("result == raw && result < limit") && message.contains("Ok(0)"),
        "{message}"
    );
    let message = rejection("refill-index", include_str!("programs/refill-index.alu"));
    assert!(
        message.contains("cannot prove the byte index") && message.contains("line[i]"),
        "{message}"
    );
}

#[test]
fn slice_results_diagnose_an_unused_overlapping_return_before_execution() {
    let source = include_str!("programs/split-result-overlap.alu");
    let message = rejection("pair-overlap", source);
    for note in [
        "ranges are disjoint",
        "borrow starts here",
        "this use still needs the bytes",
        "buffer[0..mid]",
    ] {
        assert!(message.contains(note), "{message}");
    }
}

#[test]
fn graph_identifies_the_selected_target_even_for_identical_instructions() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("constant.alu");
    std::fs::write(&source, "fn main() -> Int { 7 }").unwrap();
    let mut previous = None;
    for (target, bits) in [
        ("aarch64-apple-darwin", 64),
        ("aarch64-unknown-linux-gnu", 64),
        ("wasm32-wasip2", 32),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_alunan"))
            .args(["dump-ir", "--target", target])
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let dump = String::from_utf8(out.stdout).unwrap();
        let (header, body) = dump.split_once('\n').unwrap();
        assert_eq!(
            header,
            format!("alunan-ir 1 target {target} word-bits {bits}")
        );
        assert!(body.contains("fn main#"));
        assert_eq!(
            body,
            previous.get_or_insert_with(|| body.to_owned()).as_str()
        );
    }
}

#[test]
fn graph_cleanup_names_forwarding_handlers_and_rejects_unchecked_graphs() {
    let invoke = |command: &str, path: &str| {
        Command::new(env!("CARGO_BIN_EXE_alunan"))
            .args([command, path])
            .output()
            .unwrap()
    };
    let out = invoke("dump-ir", "tests/programs/native-handler.alu");
    assert!(out.status.success());
    let dump = String::from_utf8(out.stdout).unwrap();
    for site in [
        "p0 = Record",
        "request Record.emit via p0",
        "call twice#",
        "with Sink.emit#",
        "with Forward.emit#",
        "capture v0 count: usize",
    ] {
        assert!(dump.contains(site), "{dump}");
    }
    let path = "tests/programs/refill-index.alu";
    let bad = invoke("dump-ir", path);
    assert_eq!(bad.status.code(), Some(2));
    assert!(bad.stdout.is_empty());
    assert_eq!(bad, invoke("check", path));
}

#[test]
fn byte_catch_rejects_an_exclusive_argument_on_both_control_paths() {
    let source = include_str!("programs/panic-mut-byte.alu");
    for (name, code) in [
        ("panic-byte", source.to_owned()),
        (
            "raise-byte",
            source
                .replace("needs Panic", "needs Raise<BoundsError>")
                .replace("panic(PanicInfo(1))", "Raise.raise(BoundsError)")
                .replace("CatchPanic", "Catch<BoundsError>"),
        ),
    ] {
        let diagnostic = rejection(name, &code);
        assert!(
            diagnostic.contains("read-only validator")
                && diagnostic.contains("touch(buffer.ptr)")
                && diagnostic.contains("p: &mut u8"),
            "{diagnostic}"
        );
    }
}

#[test]
fn handler_exits_point_to_the_owner_request_and_skipped_release() {
    let message = rejection(
        "handler-leak",
        include_str!("programs/handler-skips-free.alu"),
    );
    for note in [
        "owner created here",
        "Validate.check(buffer.bytes())?",
        "this exit can skip the later release",
        "Buffer.free(move buffer, alloc)",
    ] {
        assert!(message.contains(note), "{message}");
    }
}

#[test]
fn pure_bounds_report_the_failed_call_and_the_declared_requirement() {
    for (name, src, requirement, call) in [
        (
            "weak",
            include_str!("programs/weak-bound.alu"),
            "n <= min(src.len(), dst.len())",
            "copyPrefix(src, &mut dst, n)",
        ),
        (
            "partial",
            include_str!("programs/partial-bound.alu"),
            "length > 0",
            "AtMost(last(src.len()))",
        ),
    ] {
        let diagnostic = rejection(name, src);
        for text in ["cannot prove the required count bound", requirement, call] {
            assert!(diagnostic.contains(text), "{diagnostic}");
        }
    }
}

#[test]
fn literal_bounds_reject_underflow_before_entering_the_guest() {
    let text = rejection(
        "literal-underflow",
        include_str!("programs/literal-underflow.alu"),
    );
    assert!(
        text.contains("Positive requires length > 0") && text.contains("AtMost(last(0))"),
        "{text}"
    );
}

#[test]
fn utf8_views_suggest_the_explicit_byte_conversion() {
    let output = rejection("text-index", include_str!("programs/text-index.alu"));
    assert!(
        output.contains("text[3]") && output.contains("bytes(text)[i]"),
        "{output}"
    );
}

#[test]
fn utf8_views_report_the_borrow_mutation_and_final_use() {
    let output = rejection("utf8-refill", include_str!("programs/utf8-refill.alu"));
    for label in [
        "borrow starts here",
        "buffer[3]",
        "bytes(text)",
        "still needs the bytes",
    ] {
        assert!(output.contains(label), "{output}");
    }
}

#[test]
fn text_search_rejects_reuse_before_the_match_is_printed() {
    let output = rejection(
        "search-refill",
        include_str!("programs/text-search-refill.alu"),
    );
    for label in ["source.bytes()", "source.clear()", "match move hit"] {
        assert!(output.contains(label), "{output}");
    }
}

#[test]
fn owned_strings_diagnose_raw_writes_and_live_text_in_all_commands() {
    let output = rejection("string-raw", include_str!("programs/string-raw.alu"));
    assert!(
        output.contains("expected Buffer, found String")
            && output.contains("corrupt(&mut message)"),
        "{output}"
    );
    let output = rejection("string-stale", include_str!("programs/string-stale.alu"));
    for label in [
        "message.asStr()",
        "message.appendGrowing(\"é\"",
        "bytes(saved)",
        "invalidate borrowed bytes",
    ] {
        assert!(output.contains(label), "{output}");
    }
}

#[test]
fn matcher_and_emit_report_the_missing_type_through_every_command() {
    let output = rejection("emit-wrong", include_str!("programs/emit-wrong.alu"));
    for label in [
        "report requires Emit<usize>",
        "report(7)",
        "main does not declare Emit<usize>",
    ] {
        assert!(output.contains(label), "{output}");
    }
}

#[test]
fn nominal_structs_diagnose_confused_types_and_moves_on_one_branch() {
    let output = rejection("wrong-line", include_str!("programs/wrong-line.alu"));
    assert!(
        output.contains("expected LineNumber, found Offset") && output.contains("move offset"),
        "{output}"
    );
    let output = rejection(
        "struct-stale",
        include_str!("programs/struct-after-move.alu"),
    );
    for label in ["use of a moved struct", "move number", "number.value"] {
        assert!(output.contains(label), "{output}");
    }
}

#[test]
fn matcher_and_emit_report_a_missing_implementation_on_the_borrow() {
    let output = rejection(
        "matcher-missing",
        include_str!("programs/matcher-missing.alu"),
    );
    for label in [
        "Offset does not implement Matcher",
        "check(&n",
        "receiver type declared here",
    ] {
        assert!(output.contains(label), "{output}");
    }
}

#[test]
fn library_policies_reject_both_zero_ids_and_unchecked_words() {
    let output = rejection("zero-id", include_str!("programs/zero-id.alu"));
    assert_eq!(
        output.matches("PositiveId requires value > 0").count(),
        2,
        "{output}"
    );
    for label in [
        "CustomerId { value: 0 }",
        "OrderId { value: 0 }",
        "bound defined here",
    ] {
        assert!(output.contains(label), "{output}");
    }
    let raw = include_str!("programs/refined-word.alu")
        .replace(
            "if !valid(raw) { return 1; }",
            "if args.len() < 2 { return 1; }",
        )
        .replace("word: raw", "word: args[1]");
    let output = rejection("unchecked-word", &raw);
    assert!(
        output.contains("cannot prove valid") && output.contains("Pattern { word: args[1] }"),
        "{output}"
    );
}

#[test]
fn result_pairs_cannot_be_destructured_twice() {
    let diagnostic = rejection("pair-reuse", include_str!("programs/pair-reuse.alu"));
    for label in [
        "use of a moved result",
        "first moved here",
        "(one, two)",
        "(three, four)",
    ] {
        assert!(diagnostic.contains(label), "{diagnostic}");
    }
}

#[test]
fn map_err_requires_conversion_and_complete_payload_patterns() {
    let output = rejection(
        "map-err-missing",
        include_str!("programs/map-err-missing.alu"),
    );
    for label in [
        "cannot propagate WriteError",
        "Result<Unit, SearchError>",
        "Stdout.line(line)?",
    ] {
        assert!(output.contains(label), "{output}");
    }
    let source = include_str!("programs/map-err.alu");
    for (name, edit, reason) in [
        (
            "map-wrong",
            source.replace("mapErr(SearchError.Write)", "mapErr(SearchError.Read)"),
            "SearchError.Read expects ReadError, found WriteError",
        ),
        (
            "map-missing-arm",
            source.replace("Err(SearchError.Write(_)) => 2,", ""),
            "missing match arm for Err(SearchError.Write(_))",
        ),
        (
            "map-shadow",
            source.replace("Err(SearchError.Read(_))", "Err(_: SearchError)"),
            "unreachable or invalid Result pattern",
        ),
        (
            "map-no-payload",
            source.replace("Err(SearchError.Read(_))", "Err(SearchError.Read)"),
            "bind the payload",
        ),
        (
            "map-stale",
            source.replace(
                "Stdout.line(bytes(line))",
                "buffer[0] = 0u8; Stdout.line(bytes(line))",
            ),
            "invalidate borrowed bytes",
        ),
    ] {
        let err = rejection(name, &edit);
        assert!(err.contains(reason), "{err}");
    }
}

#[test]
fn compound_guards_cannot_use_an_alternative_as_a_guarantee() {
    let diagnostic = rejection("guard-either", include_str!("programs/guard-either.alu"));
    assert!(
        diagnostic.contains("cannot prove valid") && diagnostic.contains("send(a)"),
        "{diagnostic}"
    );
    let guard = include_str!("programs/guard-or.alu");
    let diagnostic = rejection(
        "guard-or-unchecked",
        &guard.replace("args.len() < 2 ||", "args.len() < 2 &&"),
    );
    assert!(
        diagnostic.contains("cannot prove the byte index") && diagnostic.contains("args[1].len()"),
        "{diagnostic}"
    );
}

#[test]
fn literal_predicates_distinguish_false_unknown_and_exhausted() {
    let output = rejection(
        "literal-invalid",
        include_str!("programs/literal-invalid.alu"),
    );
    assert_eq!(
        output.matches("valid rejects this byte literal").count(),
        2,
        "{output}"
    );
    for label in [
        "predicate declared here",
        "useIt(raw)",
        "this use requires the predicate",
    ] {
        assert!(output.contains(label), "{output}");
    }
    let source = include_str!("programs/literal-pattern.alu");
    let dynamic = source.replace(
        "let line = b\"two\";",
        "let line = if argv.len() > 0 { b\"two\" } else { b\"ab\\n\" };",
    );
    let invalid = rejection("literal-choice", &dynamic);
    assert!(
        invalid.contains("valid rejects this byte literal") && invalid.contains(r#"b"ab\n""#),
        "{invalid}"
    );
    let unknown = rejection(
        "merged-unchecked",
        include_str!("programs/merged-unchecked.alu"),
    );
    assert!(
        unknown.contains("cannot prove valid") && !unknown.contains("rejects this byte literal"),
        "{unknown}"
    );
    let long = source.replace("b\"one\"", &format!("b\"{}\"", "a".repeat(8192)));
    let output = rejection("literal-budget", &long);
    assert!(
        output.contains("evaluation budget exhausted")
            && !output.contains("rejects this byte literal"),
        "{output}"
    );
}

#[test]
fn returned_predicates_require_evidence_on_every_return_and_at_each_provider() {
    let bad = rejection(
        "return-unchecked",
        include_str!("programs/return-unchecked.alu"),
    );
    for label in [
        "cannot prove valid for this return value",
        "declared return type requires this predicate",
        "return p;",
        "check this predicate before returning",
    ] {
        assert!(bad.contains(label), "{bad}");
    }
    let source = include_str!("programs/returned-pattern.alu");
    for (i,(edit, message)) in [
        (source.replace("-> SearchPattern", "-> Bytes"),"does not match Choose.select"),
        (source.replace("choose(p: Bytes) -> Pattern", "choose(p: Bytes) -> Bytes"), "callback `choose` does not match"),
        (source.replace("choose(p) }","p }"),"cannot prove valid for this return value"),
        (source.replace("display(checked);","data[1] = b'z'; display(checked);"),"borrowed bytes"),
        (source.replace("display(apply(&data[0..2], choose));","let saved = apply(&data[0..2], choose); data[0] = b'a'; display(saved);"),"borrowed bytes"),
        (source.replace("type SearchPattern = Pattern;", "type SearchPattern = { x: Bytes | other(x) }; fn other(x: Bytes) -> Bool { valid(x) }"),"does not match Choose.select"),
        (source.replace("b\"fallback\"","b\"\""),"valid rejects this byte literal"),
        (source.replace("fn apply", "fn weaken(x: Bytes, g: fn(Bytes) -> Bytes) -> Pattern { apply(x, g) } fn apply"),"callback `g` does not match"),
    ].into_iter().enumerate() {
        let diagnostic = rejection(&format!("return-contract-{i}"), &edit);
        assert!(diagnostic.contains(message), "{message}: {diagnostic}");
    }
}

#[test]
fn checked_paths_require_both_guard_names_and_keep_the_original_loan() {
    let bad = rejection("missing-rule", include_str!("programs/missing-rule.alu"));
    assert!(
        bad.contains("cannot prove auditName") && bad.contains("record(raw, raw)"),
        "{bad}"
    );
    let source = include_str!("programs/shared-rule.alu")
        .replace(
            "let raw = argv[1];",
            "let mut data = [b'a'; 1]; let raw = &data[0..1];",
        )
        .replace(
            "if !logName(raw) || !auditName(raw)",
            "if !logName(raw) { return 1; } data[0] = b'b'; if !auditName(raw)",
        )
        .replace("record(raw, raw);", "");
    let conflict = rejection("stale-rule", &source);
    assert!(
        conflict.contains("borrowed bytes") && conflict.contains("auditName(raw)"),
        "{conflict}"
    );
}

#[test]
fn work_count_keeps_int_distinct_from_usize_and_checks_its_range() {
    let bad = rejection(
        "work-wrong-count",
        include_str!("programs/work-wrong-count.alu"),
    );
    assert!(
        bad.contains("expected Result<Int, ReadError>, found Result<usize, ReadError>"),
        "{bad}"
    );
    let overflow = rejection(
        "work-too-large",
        &include_str!("programs/work-count.alu").replace("Ok(7)", "Ok(9223372036854775808)"),
    );
    assert!(
        overflow.contains("literal does not fit Int") && overflow.contains("9223372036854775808"),
        "{overflow}"
    );
}

#[test]
fn paired_errors_check_order_arity_ownership_and_index_proofs() {
    let program = include_str!("programs/work-cleanup.alu");
    let buffer = include_str!("programs/paired-buffer.alu");
    for (i, (source, reason)) in [
        (
            include_str!("programs/paired-wrong.alu").to_owned(),
            "Failed.Cleanup field 1 requires Int",
        ),
        (
            include_str!("programs/paired-wrong.alu").to_owned(),
            "expected Int, found WriteError",
        ),
        (
            program.replace("Both(w, c)) => w.", "Both(w)) => w."),
            "expects 2 payload bindings",
        ),
        (
            program.replace("Both(move w, move c)),", "Both(move w)),"),
            "expects 2 payload values",
        ),
        (
            program.replace("Both(w, c)) => w.", "Both(w, w)) => w."),
            "pattern shadows",
        ),
        (
            program.replace("match move cleanup", "match &cleanup"),
            "borrowed error",
        ),
        (
            buffer.replace("n < 2 && ", ""),
            "cannot prove the byte index",
        ),
        (
            buffer.replace(
                "Ok(buffer) => -> Int { Buffer.free(move buffer, alloc); 3 }",
                "Ok(_) => 3",
            ),
            "cannot discard a buffer owner",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let diagnostic = rejection(&format!("paired-error-{i}"), &source);
        assert!(diagnostic.contains(reason), "{reason}: {diagnostic}");
    }
}

#[test]
fn finish_outcomes_require_both_results_and_the_complete_error_set() {
    let missing = rejection(
        "finish-missing",
        include_str!("programs/finish-missing.alu"),
    );
    assert!(
        missing.contains("missing match arm") && missing.contains(".Both(_, _)"),
        "{missing}"
    );
    let count = include_str!("programs/finish-count.alu");
    for (i, (edit, expected)) in [
        (
            count.replace(
                "finish(move work, move closed)",
                "finish(work, move closed)",
            ),
            "use move to transfer a Result",
        ),
        (
            count.replace(
                "finish(move work, move closed)",
                "finish(move closed, move work)",
            ),
            "Result<Unit, C>",
        ),
        (
            count.replace("Ok(finish(", "discard move work; Ok(finish("),
            "use of a moved result",
        ),
        (
            count.replace("OpenError | Combined", "OpenError"),
            "cannot propagate FinishError<Int, ReadError, CloseError>",
        ),
        (
            count.replace("Int, ReadError, CloseError", "Int, CloseError, ReadError"),
            "cannot propagate FinishError<Int, ReadError, CloseError>",
        ),
        (
            count.replace("Combined.Both(_, _)", "Combined.Both(_)"),
            "expects 2 payload bindings",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let diagnostic = rejection(&format!("finish-{i}"), &edit);
        assert!(diagnostic.contains(expected), "{expected}: {diagnostic}");
    }
}

#[test]
fn finish_owned_requires_an_explicit_release_or_transfer_on_every_exit() {
    let discard = include_str!("programs/finish-discard.alu");
    let string = include_str!("programs/finish-string.alu");
    let owned = include_str!("programs/finish-owned.alu");
    for (i, (source, reason)) in [
        (discard.to_string(), "cannot discard the cleanup owner"),
        (discard.replace("Cleanup(_, _)", "Cleanup(unused, _)"), "release the buffer on every path"),
        (discard.replace("Err(FinishError.Work(_)) => (),\n        Err(FinishError.Cleanup(_, _)) => (),\n        Err(FinishError.Both(_, _))", "Err(_)"), "match FinishError.Cleanup"),
        (discard.replace("Cleanup(_, _)) => ()", "Cleanup(s, _)) => -> Unit { String.free(move s, alloc); String.free(move s, alloc) }"), "use of a released buffer"),
        (string.replace("extend(&mut part, alloc)", "-> Bool { String.free(move part, alloc); true }"), "cannot free a borrowed buffer"),
        (string.replace("match move result", "discard Stdout.line(bytes(before)); match move result"), "invalidate borrowed bytes"),
        (owned.replace("FinishError<Buffer<A>", "FinishError<String<A>"), "must match the work type and allocator identity"),
        (owned.replace("let valid = match", "discard move result; let valid = match"), "cannot discard"),
    ].into_iter().enumerate() {
        let error = rejection(&format!("finish-owned-{i}"), &source);
        assert!(error.contains(reason), "{i} expected {reason}: {error}");
    }
}

#[test]
fn result_transfer_checks_the_parameter_before_releasing_the_caller() {
    let source = include_str!("programs/result-transfer.alu");
    let wrong = include_str!("programs/result-transfer-wrong.alu");
    for (i, (edit, reason)) in [
        (wrong.to_owned(), "expected X, found Y"),
        (source.replace("combine(move original,", "combine(original,"), "use move to transfer a Result"),
        (source.replace("    move pending", "    return Err(OutOfMemory);"), "without String.free"),
        (source.replace("    send(move result", "    discard send(move result, alloc); send(move result"), "use of a moved result"),
        (source.replace("mut outcome:", "outcome:"), "borrow it exclusively"),
        (source.replace("    send(move result", "    send(move original"), "send expects Result<String, FinishError"),
        (source.replace("fn forward<A>(pending: Result<String<A>, OutOfMemory>) -> Result<String<A>, OutOfMemory>", "fn forward<A>(pending: Result<Buffer<A>, OutOfMemory>) -> Result<Buffer<A>, OutOfMemory>"), "forward expects Result<Buffer"),
        (source.replace("let result = combine", "let saved = match &original { Ok(text) => text.asStr(), Err(_) => \"\" }; let result = combine").replace("    send(move result", "    discard Stdout.line(bytes(saved)); send(move result"), "invalidate borrowed bytes"),
    ].into_iter().enumerate() {
        let error = rejection(&format!("result-transfer-{i}"), &edit);
        assert!(error.contains(reason), "{i} expected {reason}: {error}");
    }
}

#[test]
fn record_fields_identify_missing_mistyped_or_invalidated_values() {
    let source = include_str!("programs/record-fields.alu");
    let proofs = include_str!("programs/record-proofs.alu");
    for (i, (edit, reason)) in [
        (
            source.replace("line: Positive", "text: Positive"),
            "duplicate field `text`",
        ),
        (source.replace("line: 7,", ""), "missing field `line`"),
        (
            source.replace("line: 7,", "line: 7, line: 8,"),
            "duplicate field `line`",
        ),
        (
            source.replace("text: raw", "textz: raw"),
            "no field `textz`",
        ),
        (
            source.replace("marked: mark(7)", "marked: 7"),
            "expected Bool",
        ),
        (source.replace("line: 7", "line: 0"), "required count bound"),
        (
            source.replace("text: b\"none\"", "text: b\"\""),
            "present rejects",
        ),
        (
            source.replace("saved.text", "hit.text"),
            "use of a moved struct",
        ),
        (
            proofs.replace("line(row.other)", "line(row.text)"),
            "invalidate borrowed bytes",
        ),
        (
            proofs.replace("print(saved.text)", "print(saved.other)"),
            "present rejects",
        ),
        (
            include_str!("programs/record-wrong-guard.alu").to_owned(),
            "index is below",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let diagnostic = rejection(&format!("record-fields-{i}"), &edit);
        assert!(
            diagnostic.contains(reason),
            "{i} expected {reason}: {diagnostic}"
        );
    }
}

#[test]
fn typed_remainders_reject_incomplete_moves_and_unrelated_field_sets() {
    let source = include_str!("programs/typed-remainders.alu");
    let views = include_str!("programs/remainder-views.alu");
    for (i, (edit, reason)) in [
        (
            include_str!("programs/remainder-removed.alu").to_owned(),
            "has no field `file`",
        ),
        (
            source.replace("only { count }", "only { coutn }"),
            "no field `coutn`",
        ),
        (
            source.replace("without { file }", "without { flie }"),
            "no field `flie`",
        ),
        (
            source.replace("without { file }", "without { file, file }"),
            "duplicate field `file`",
        ),
        (
            source.replace("let { file, ..rest }", "let { file, file, ..rest }"),
            "duplicate field `file`",
        ),
        (
            source.replace("let { file, ..rest }", "let { file, ..file }"),
            "duplicate binding `file`",
        ),
        (
            source.replace("let { file, ..rest }", "let { file }"),
            "bind all remaining fields",
        ),
        (
            source.replace("bytes(file)", "bytes(state.file)"),
            "use of a moved struct",
        ),
        (
            source.replace("bytes(file)", "bytes(rest.file)"),
            "has no field `file`",
        ),
        (
            source.replace(
                "let { file, ..rest } = move state;",
                "let file = move state.file;",
            ),
            "cannot move a single field",
        ),
        (
            source.replace("= move state;", "= state;"),
            "use move to transfer a struct",
        ),
        (
            source.replace("-> Progress from state", "-> SearchState from state"),
            "expected SearchState, found SearchState without { file }",
        ),
        (
            source.replace("report(move progress)", "move progress"),
            "expected SearchState without { file, pattern }",
        ),
        (
            source.replace(
                "type Statistics = SearchState only { count };",
                "struct Statistics { count: Positive }",
            ),
            "expected Statistics",
        ),
        (
            views.replace("a[0] = b'z'", "b[0] = b'z'"),
            "invalidate borrowed bytes",
        ),
        (
            views.replace(" implements Copy", ""),
            "does not implement Copy",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let diagnostic = rejection(&format!("typed-remainders-{i}"), &edit);
        assert!(
            diagnostic.contains(reason),
            "{i} expected {reason}: {diagnostic}"
        );
    }
}

#[test]
fn owned_remainder_rejects_leaks_partial_moves_and_stale_loans() {
    let source = include_str!("programs/owned-remainder.alu");
    let views = include_str!("programs/owned-views.alu");
    for (i, (edit, reason)) in [
        (
            include_str!("programs/owned-field-leak.alu").to_owned(),
            "releasing or transferring field `payload`",
        ),
        (
            source.replace("struct State<A> {", "struct State<A> implements Copy {"),
            "cannot implement Copy because `data` owns storage",
        ),
        (
            source.replace(
                "let pending = send",
                "let duplicate = copy state; let pending = send",
            ),
            "does not implement Copy",
        ),
        (
            source.replace(
                "let pending = send",
                "discard state.data; let pending = send",
            ),
            "split the struct",
        ),
        (
            source.replace(
                "let pending = send",
                "discard move state; let pending = send",
            ),
            "cannot discard an owner",
        ),
        (
            source.replace("defer String.free(move label, alloc);", ""),
            "without String.free",
        ),
        (
            source.replace("..pending }", ".._ }"),
            "cannot abandon an owned remainder",
        ),
        (
            source.replace(
                "let stats = finishLabel",
                "discard state.count; let stats = finishLabel",
            ),
            "use of a moved struct",
        ),
        (
            source.replace(
                "let stats = finishLabel",
                "if args.len() > 0 { return 1; } let stats = finishLabel",
            ),
            "releasing or transferring field `label`",
        ),
        (
            source.replace(
                "let stats = finishLabel",
                "let old = move pending; let stats = finishLabel",
            ),
            "use of a moved struct",
        ),
        (
            source.replace(
                "    State { label:",
                "    defer Buffer.free(move buffer, alloc); State { label:",
            ),
            "reserved by defer",
        ),
        (
            views.replace(
                "discard Stdout.line(view);",
                "bytes[0] = b'y'; discard Stdout.line(view);",
            ),
            "invalidate borrowed bytes",
        ),
        (
            views.replace("    line\n", "    data.bytes()\n"),
            "released buffer",
        ),
        (
            views.replace("line: input", "line: b.bytes()"),
            "moved buffer",
        ),
        (
            views
                .replace("    unpack(Mixed", "    let a = [b'a'; 2]; unpack(Mixed")
                .replace("line: input", "line: &a[0..2]"),
            "escape",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let diagnostic = rejection(&format!("owned-remainder-{i}"), &edit);
        assert!(
            diagnostic.contains(reason),
            "{i} expected {reason}: {diagnostic}"
        );
    }
}

#[test]
fn callback_bound_checks_result_helpers_even_without_a_raising_caller() {
    let source = include_str!("programs/callback-result-open.alu");
    for (i, suffix) in ["", "?", "??"].into_iter().enumerate() {
        let code = source.replace("bridge(notify)", &format!("bridge(notify){suffix}"));
        let error = rejection(&format!("callback-bound-forward-{i}"), &code);
        assert!(error.contains("require `F: NoRaise`"), "{error}");
    }
    let source = include_str!("programs/callback-result-forward.alu");
    let error = rejection("callback-bound-owner", &source.replace("E: NoRaise", "E"));
    assert!(error.contains("require `E: NoRaise`"), "{error}");
}

#[test]
fn handoff_rejects_provably_dead_breaks_before_cleanup() {
    let source = include_str!("programs/handoff-dead-break.alu");
    for (i, guard) in [
        "false",
        "0 == 1",
        "flag && !flag",
        "flag != false && flag != true",
        "state.n < 2 && state.n >= 2",
    ]
    .into_iter()
    .enumerate()
    {
        let code = source.replace("flag && !flag", guard);
        let error = rejection(&format!("handoff-dead-{i}"), &code);
        assert!(
            error.contains("reachable break") && error.contains("owner acquired here"),
            "{error}"
        );
    }
}

#[test]
fn receiver_fields_require_available_fields_at_calls_and_check_the_method_body() {
    let source = include_str!("programs/receiver-fields.alu");
    let missing = include_str!("programs/receiver-missing.alu");
    for (i, (edit, reason)) in [
        (missing.to_owned(), "lacks required field `count`"),
        (
            source.replace("self.count - 1", "self.pattern.len()"),
            "has no field `pattern`",
        ),
        (
            source.replace("self.count - 1", "bytes(nameOf(&self)).len()"),
            "lacks required field `file`",
        ),
        (
            source.replace("self.count - 1", "self.bytes().len()"),
            "lacks required field `pattern`",
        ),
        (
            source.replace("fn hits(self only { &count })", "fn hits(&self)"),
            "lacks required field `file`",
        ),
        (
            source.replace(
                "fn hits(self only { &count })",
                "fn hits(self only { &count, &count })",
            ),
            "duplicate field `count`",
        ),
        (
            source.replace(
                "fn hits(self only { &count })",
                "fn hits(self only { &coutn })",
            ),
            "has no field `coutn`",
        ),
        (
            source.replace("total(&progress)", "total(progress)"),
            "borrow the struct with `&`",
        ),
        (
            source.replace("progress.print(7);", "discard state.hits();"),
            "use of a moved struct",
        ),
        (
            source.replace("progress.print(7);", "discard progress.name();"),
            "lacks required field `file`",
        ),
        (
            source.replace(
                "let view = progress.bytes();",
                "let view = progress.bytes(); line[0] = b'y';",
            ),
            "invalidate borrowed bytes",
        ),
        (
            source
                .replace("total(&progress)", "total(&other)")
                .replace(
                    "type Positive",
                    "struct Other { count: usize } type Positive",
                )
                .replace(
                    "let mut line",
                    "let other = Other { count: 8 }; let mut line",
                ),
            "expected a receiver from",
        ),
        (
            source.replace(
                "threshold: usize) -> Unit needs Stdout",
                "threshold: usize) -> Unit",
            ),
            "Stdout",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let error = rejection(&format!("receiver-fields-{i}"), &edit);
        assert!(error.contains(reason), "{i} expected {reason}: {error}");
    }
}

#[test]
fn permission_aliases_check_each_expanded_input_and_result_field() {
    let source = include_str!("programs/permission-aliases.alu");
    for (i, (code, reason)) in [
        (
            include_str!("programs/permission-wrong-source.alu").to_owned(),
            "`row.pattern` is outside",
        ),
        (
            source.replace(" from state.buffer", ""),
            "ambiguous borrow from state",
        ),
        (
            source.replace("from state.buffer", "from state"),
            "ambiguous borrow from state",
        ),
        (
            source.replace("from state.buffer", "from state.file"),
            "has no field `file`",
        ),
        (
            source.replace("from self.buffer", "from self.pattern"),
            "`self.buffer` is outside",
        ),
        (
            source.replace("from self.buffer", "from {self.buffer,self.buffer}"),
            "duplicate input",
        ),
        (
            source.replace("data[0] =", "data[3] ="),
            "invalidate borrowed bytes",
        ),
        (
            source.replace(
                "type Inspect = ScanAccess;",
                "struct Wrong { access: ScanAccess }",
            ),
            "struct field",
        ),
        (
            source.replace("impl SearchState", "struct Wrong { n: usize } impl Wrong"),
            "expected a permission for Wrong",
        ),
        (
            source.replace("-> Option<Bytes> from self.buffer", "-> ScanAccess"),
            "parameter or receiver",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let diagnostic = rejection(&format!("permission-alias-{i}"), &code);
        assert!(
            diagnostic.contains(reason),
            "expected {reason}: {diagnostic}"
        );
    }
}

#[test]
fn mixed_field_borrows_enforce_writes_and_bounds_in_all_commands() {
    let source = include_str!("programs/mixed-fields.alu");
    let forward = include_str!("programs/mixed-forward.alu");
    for (i, (code, reason)) in [
        (
            include_str!("programs/mixed-stale.alu").to_owned(),
            "byte index",
        ),
        (
            source.replace("let mut state", "let state"),
            "mutable binding",
        ),
        (
            source.replace("scanLine(&mut state)", "scanLine(&state)"),
            "with `&mut`",
        ),
        (
            source.replace("&mut count", "&count"),
            "`&mut count` permission",
        ),
        (
            source.replace("state.count += 1", "state.pattern = b\"\""),
            "`&mut pattern` permission",
        ),
        (
            source.replace("&mut count", "&mut count, &count"),
            "duplicate field",
        ),
        (
            source.replace("pattern[0] = b'b'", "buffer[0] = b'b'"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace(
                "if state.count < line.len() { state.count += 1; }",
                "state.count += 1;",
            ),
            "sum fits usize",
        ),
        (
            source.replace("fn reset(&mut self)", "fn reset(self: &mut Self<Unknown>)"),
            "without type arguments",
        ),
        (
            forward.replace("count.n = 2", "count.n = 4"),
            "cannot prove",
        ),
        (
            forward.replace("row.n = 0;", "let other = move row; row.n = 0;"),
            "moved struct",
        ),
        (
            forward.replace("let { file, ..rest }", "let { ch, ..rest }"),
            "lacks required field `ch`",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let diagnostic = rejection(&format!("mixed-fields-{i}"), &code);
        assert!(
            diagnostic.contains(reason),
            "expected {reason}: {diagnostic}"
        );
    }
}

#[test]
fn mixed_field_borrows_report_the_binding_conflict_and_last_use() {
    let bad = include_str!("programs/held-whole.alu");
    let err = rejection("held-whole", bad);
    for marker in [
        "conflicting borrow of field `buffer`",
        "&row.buffer",
        "&mut row",
        "line.*",
    ] {
        assert!(err.contains(marker), "{err}");
    }
    let source = include_str!("programs/held-fields.alu");
    for (i, (code, reason)) in [
        (
            source.replace("&mut row.file", "&row.file"),
            "shared field reference",
        ),
        (
            source.replace("row.visit();", "let other = move row;"),
            "use of a moved struct",
        ),
        (
            source.replace("count.* = 3;", "all.count = 3; count.* = 3;"),
            "conflicting borrow",
        ),
        (
            source.replace("count.* = 3;", "row.count = 3; count.* = 3;"),
            "conflicting borrow",
        ),
        (
            source.replace("let all = &mut row", "let mut all = &row"),
            "mutable binding",
        ),
        (
            source.replace("file.* = b'z';", "file = b'z';"),
            "assignment requires",
        ),
        (
            source.replace("Stdout.line(line.*)", "Stdout.line(line)"),
            "use `.*`",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let error = rejection(&format!("held-field-{i}"), &code);
        assert!(error.contains(reason), "expected {reason}: {error}");
    }
}

#[test]
fn method_exits_check_the_receiver_and_marker_in_all_commands() {
    let diagnostic = rejection(
        "method-catch-write",
        include_str!("programs/method-catch-write.alu"),
    );
    for note in [
        "catch requires a read-only validator",
        "pattern.validate()",
        "&mut checked",
    ] {
        assert!(diagnostic.contains(note), "{diagnostic}");
    }
    let source = include_str!("programs/method-exits.alu");
    for call in ["self.check(2)", "candidate.validate()"] {
        let diagnostic = rejection("method-bare", &source.replace(&format!("{call}?"), call));
        assert!(
            diagnostic.contains("add `?`") && diagnostic.contains(call),
            "{diagnostic}"
        );
    }
}

#[test]
fn borrowed_patterns_preserve_permissions_and_report_conflicts() {
    let stale = include_str!("programs/borrow-pattern-stale.alu");
    let err = rejection("borrow-pattern", stale);
    for text in [
        "conflicting borrow of field `count`",
        "borrow starts here",
        "row.count = 2",
        "count.*",
    ] {
        assert!(err.contains(text), "{err}");
    }
    let source = include_str!("programs/borrow-pattern.alu");
    for (edit, reason) in [
        (
            source.replace("&mut row;", "&row;"),
            "cannot write through a shared",
        ),
        (
            source.replace("&mut active", "&active"),
            "`&mut active` permission",
        ),
        (
            source.replace("count, .._", "count, count, .._"),
            "duplicate field",
        ),
        (
            source.replace("active, count", "active, missing"),
            "missing",
        ),
        (
            source.replace("if active", "discard text.*; if active"),
            "moved struct",
        ),
        (
            source.replace("if active", "discard _; if active"),
            "unknown variable",
        ),
    ] {
        let diagnostic = rejection("borrow-pattern-edit", &edit);
        assert!(
            diagnostic.contains(reason),
            "{diagnostic} expected {reason}"
        );
    }
}

#[test]
fn named_lifetimes_report_the_unlisted_field_in_every_command() {
    let bad = include_str!("programs/named-lifetime-wrong.alu");
    for src in [
        bad.to_owned(),
        bad.replace("select<'buf>", "select")
            .replace("&'buf buffer", "&buffer")
            .replace("&'buf [u8]", "&[u8] from row.buffer"),
    ] {
        let diagnostic = rejection("named-lifetime", &src);
        assert!(
            diagnostic.contains("`row.prefix` is outside the declared return sources"),
            "{diagnostic}"
        );
    }
}

#[test]
fn stored_lifetimes_reject_a_window_over_local_storage_in_every_command() {
    let bad = include_str!("programs/window-escape.alu");
    let e = rejection("window-escape", bad);
    for label in [
        "borrowed bytes could escape",
        "&line[0..2]",
        "window.bytes()",
    ] {
        assert!(e.contains(label), "{e}");
    }
}

#[test]
fn callback_lifetimes_point_to_both_signatures_for_the_wrong_source() {
    let bad = include_str!("programs/callback-lifetime-wrong.alu");
    let err = rejection("callback-lifetime", bad);
    for text in [
        "callback `pick`",
        "borrowing from argument 1",
        "borrows from argument 2",
        "from right",
        "fn<'line>",
    ] {
        assert!(err.contains(text), "{err}");
    }
}

#[test]
fn field_storage_reports_the_move_that_invalidates_a_view() {
    let stale = include_str!("programs/field-storage-stale.alu");
    let error = rejection("field-storage", stale);
    for text in [
        "invalidate borrowed bytes",
        "state.data.bytes()",
        "move state",
        "Stdout.line(line)",
    ] {
        assert!(error.contains(text), "{error}");
    }
}

#[test]
fn field_writes_need_permission_and_end_earlier_views() {
    let source = include_str!("programs/field-writes.alu");
    let stale = include_str!("programs/field-writes-stale.alu");
    for (edit, reason) in [
        (stale.to_owned(), "invalidate borrowed bytes"),
        (
            stale.replace("let view = state.data.bytes();", "let b = &mut state.data; let view = b.*.bytes();")
                .replace("state.data.clear();", "b.*.clear();"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("state.rename();", "let via = &mut state.label; let old = via.*.asStr(); discard via.*.appendWithinCapacity(old);"),
            "invalidate borrowed bytes",
        ),
        (
            stale.replace(
                "state.data.clear();",
                "discard appendWithinCapacity(&mut state.data, view);",
            ),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("only { &mut data }", "only { &data }"),
            "&mut data",
        ),
        (
            source.replace("let saved = &mut", "let saved = &"),
            "shared field reference",
        ),
        (
            source.replace("state.rename();", "state.replace();"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace(
                "state.rename();",
                "discard appendGrowing(&mut state.data, b\"more\", alloc);",
            ),
            "invalidate borrowed bytes",
        ),
        (
            source.replace(
                "state.rename();",
                "let old = state.label.asStr(); discard state.label.appendWithinCapacity(old);",
            ),
            "invalidate borrowed bytes",
        ),
        (
            source.replace(
                "state.rename();",
                "discard state.label.appendWithinCapacity(state.label.asStr());",
            ),
            "already borrowed",
        ),
        (
            source.replace(
                "state.rename();",
                "discard appendGrowing(&mut state.label, b\"more\", alloc);",
            ),
            "String method",
        ),
        (
            source.replace(
                "state.rename();",
                "discard state.label.appendWithinCapacity(b\"raw\");",
            ),
            "expected &str",
        ),
        (
            source.replace("    0\n", "    state.data.clear(); 0\n"),
            "moved struct",
        ),
    ] {
        let diagnostic = rejection("field-writes", &edit);
        assert!(
            diagnostic.contains(reason),
            "{diagnostic} expected {reason}"
        );
    }
}

#[test]
fn field_growth_requires_the_identity_even_when_forwarded() {
    let bad = include_str!("programs/field-growth-wrong.alu");
    let good = include_str!("programs/field-growth.alu");
    let error = rejection("field-growth", bad);
    for text in [
        "expected S, found P",
        "identity fixed by this argument",
        "fill(&mut state, other)",
    ] {
        assert!(error.contains(text), "{error}");
    }
    for (edit, reason) in [
        (
            good.replace("State<S> only", "State only"),
            "growth requires a named allocator identity",
        ),
        (
            good.replace("&mut State<P>", "&mut State"),
            "name the allocator identity",
        ),
        (
            good.replace(
                "State<S> only { &mut data }",
                "State<S> only { &mut count }",
            ),
            "selects no owned storage",
        ),
        (
            good.replace("State<S> only", "State<Missing> only"),
            "declared allocator identity",
        ),
        (
            good.replace("State<S> only { &mut label }", "State<S> only { &label }"),
            "requires a mutable binding",
        ),
        (
            good.replace("rename(alloc, &mut state);", "prepare(&mut state, alloc);"),
            "invalidate borrowed bytes",
        ),
        (
            good.replace("needs Alloc<P>, Free<P>", "needs Alloc<P>"),
            "Free<P>",
        ),
    ] {
        let diagnostic = rejection("field-growth", &edit);
        assert!(
            diagnostic.contains(reason),
            "{diagnostic} expected {reason}"
        );
    }
}

#[test]
fn method_growth_checks_the_receiver_and_points_to_the_allocator_argument() {
    let bad = include_str!("programs/method-growth-wrong.alu");
    let good = include_str!("programs/method-growth.alu");
    let diagnostic = rejection("method-growth", bad);
    for text in [
        "State.append: expected Q, found P",
        "identity fixed by this argument",
        "state.append(b\"other\", pool)",
    ] {
        assert!(diagnostic.contains(text), "{diagnostic}");
    }
    for (edit, reason) in [
        (
            good.replace("impl<S> State<S>", "impl<S> State<A>"),
            "expected allocator identity `S`",
        ),
        (
            good.replace("fn fill(", "fn fill<S>("),
            "duplicate allocator identity",
        ),
        (
            good.replace("self only { &mut label }", "self only { &mut count }"),
            "receiver selects no owned storage",
        ),
        (
            good.replace("self only { &mut label }", "&mut self"),
            "lacks required field `count`",
        ),
        (
            good.replace("row.rename(\"label\", alloc);", "row.fill(alloc);"),
            "invalidate borrowed bytes",
        ),
        (
            good.replace("needs Alloc<S>, Free<S>", "needs Alloc<S>"),
            "Free<S>",
        ),
        (
            String::from("struct Count { n: usize } impl<S> Count<S> {}"),
            "Count has no allocator identity",
        ),
    ] {
        let diagnostic = rejection("method-growth", &edit);
        assert!(
            diagnostic.contains(reason),
            "{diagnostic} expected {reason}"
        );
    }
}

#[test]
fn borrowed_pairs_report_origin_move_and_later_match() {
    let bad = include_str!("programs/borrow-pair-stale.alu");
    let good = include_str!("programs/borrow-pair.alu");
    let diagnostic = rejection("borrow-pair", bad);
    for text in [
        "result 2 of the pair",
        "&outcomes",
        "move outcomes",
        "match &last",
    ] {
        assert!(diagnostic.contains(text), "{diagnostic}");
    }
    for (edit, reason) in [
        (good.replace("match &size", "match move size"), "cannot move a borrowed result"),
        (good.replace("match &size", "match &mut size"), "shared result exclusively"),
        (good.replace("match &size", "match size.*"), "match &size"),
        (good.replace("let mut outcomes", "let outcomes"), "with let mut"),
        (good.replace("let (size, _) =", "let (size, alias) =").replace("let (count, byte)", "discard match &alias { Ok(_) => true, Err(_: BoundsError) => false }; let (count, byte)"), "result 2 of the pair"),
        (good.replace("let (size, _) =", "discard move outcomes; let (size, _) ="), "moved result"),
        (good.replace("let (size, _) =", "let (size, size) ="), "duplicate binding"),
    ] {
        let error = rejection("borrow-pair", &edit);
        assert!(error.contains(reason), "{error} expected {reason}");
    }
}

#[test]
fn borrowed_remainders_report_the_field_in_the_original_record() {
    let bad = include_str!("programs/borrow-rest-stale.alu");
    let good = include_str!("programs/borrow-rest.alu");
    let owned = include_str!("programs/borrow-rest-owned.alu");
    let err = rejection("borrow-rest", bad);
    for text in [
        "conflicting borrow of field `active`",
        "..rest",
        "row.active = false",
        "rest.active",
    ] {
        assert!(err.contains(text), "{err}");
    }
    for (edit, reason) in [
        (
            good.replace("rest.reset();", "row.active = true; rest.reset();"),
            "field `active`",
        ),
        (
            good.replace("rest.reset();", "discard rest.code;"),
            "no field `code`",
        ),
        (
            good.replace(
                "let n = &mut remaining.n;",
                "let n = &mut remaining.active;",
            ),
            "no field `active`",
        ),
        (
            good.replace("= &mut rest;", "= &rest;"),
            "shared field reference",
        ),
        (
            good.replace("row.active = true;", "discard move row;"),
            "use of a moved struct",
        ),
        (
            good.replace("rest.reset();", "discard move rest;"),
            "cannot move",
        ),
        (
            owned.replace("both.rename(alloc);", "both.data.clear();"),
            "invalidate borrowed bytes",
        ),
        (
            owned
                .replace("let view = both.data.bytes();", "")
                .replace("let { ready,", "let view = rest.data.bytes(); let { ready,"),
            "invalidate borrowed bytes",
        ),
        (
            owned.replace(
                "both.rename(alloc);",
                "discard appendGrowing(&mut both.data, view, alloc);",
            ),
            "invalidate borrowed bytes",
        ),
    ] {
        let error = rejection("borrow-rest", &edit);
        assert!(error.contains(reason), "{error} expected {reason}");
    }
}

#[test]
fn window_parameters_check_field_positions_and_separate_binders() {
    let bad = include_str!("programs/window-parameter-wrong.alu");
    let source = include_str!("programs/window-parameter.alu");
    let handler = include_str!("programs/window-operation.alu");
    let callback = source.replace("-> &'x [u8]", "-> &'y [u8]");
    let error = rejection("window-parameter", &callback);
    for text in ["callback `select`", "argument 1.bytes", "argument 1.key"] {
        assert!(error.contains(text), "{error}");
    }
    for (edit, reason) in [
        (bad.to_string(), "`view.bytes` is outside"),
        (
            source.replace("view.bytes", "view.key"),
            "`view.key` is outside",
        ),
        (
            source.replace("&Window<'x, 'y>", "&Window<'a, 'y>"),
            "undeclared lifetime `'a`",
        ),
        (
            source.replace("&Window<'line, 'k>", "&Window<'line>"),
            "expected 2 lifetime arguments",
        ),
        (
            source.replace("&mut Window<'text, 'key>", "&mut Window<'text, 'text>"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("&mut Window<'text, 'key>", "&Window<'text, 'key>"),
            "&mut count",
        ),
        (
            source.replace("prefix[0] =", "line[0] ="),
            "invalidate borrowed bytes",
        ),
        (
            handler
                .replace("-> &'x [u8]", "-> &'y [u8]")
                .replace("view.bytes", "view.key"),
            "does not match",
        ),
        (
            handler.replace("key[0] =", "line[0] ="),
            "invalidate borrowed bytes",
        ),
    ] {
        let diagnostic = rejection("window-parameter", &edit);
        assert!(
            diagnostic.contains(reason),
            "{diagnostic} expected {reason}"
        );
    }
}

#[test]
fn stored_allocator_separates_the_borrowed_input_from_owned_storage() {
    let bad = include_str!("programs/stored-allocator-wrong.alu");
    let source = include_str!("programs/stored-allocator.alu");
    for (edit, reason) in [
        (
            bad.to_owned(),
            "`self.data` is outside the declared return sources",
        ),
        (
            source.replace("state: &mut State<'a, P>", "state: &mut State<'a>"),
            "name the allocator identity",
        ),
        (
            source.replace(
                "let source = state.save(pool);",
                "let source = state.data.bytes();",
            ),
            "`state.data` is outside",
        ),
        (
            source.replace("let { data, label", "line[0] = b'q'; let { data, label"),
            "invalidate borrowed bytes",
        ),
        (
            source.replace(
                "fn prepare<'a, P>(state: &mut State<'a, P>",
                "fn prepare<'a, P, Q>(state: &mut State<'a, Q>",
            ),
            "expected Q, found P",
        ),
        (
            source.replace(
                "let original = prepare(&mut state, alloc);",
                "let original = state.data.bytes(); discard prepare(&mut state, alloc);",
            ),
            "invalidate borrowed bytes",
        ),
        (
            source.replace("State<'line, S>", "State<'line, T>"),
            "expected allocator identity `S`",
        ),
    ] {
        let diagnostic = rejection("stored-allocator", &edit);
        assert!(
            diagnostic.contains(reason),
            "{diagnostic} expected {reason}"
        );
    }
}

#[test]
fn explicit_discard_requires_the_effect_and_accounts_for_the_success_value() {
    let source = include_str!("programs/explicit-discard.alu");
    for (name, edit, expected) in [
        (
            "unused-count",
            source.replacen("discard Writer.send", "Writer.send", 1),
            "unused usize value",
        ),
        (
            "unused-outcome",
            source.replace(
                "discard Writer.send(b\"first\");",
                "Writer.send(b\"first\");",
            ),
            "unused Result<usize, WriteError> value",
        ),
        (
            "discard-effect",
            source.replace("needs Writer", ""),
            "Writer.send requires Writer",
        ),
        (
            "discard-pair",
            include_str!("programs/discard-pair.alu").to_owned(),
            "cannot discard an owner in (Buffer, String)",
        ),
    ] {
        let error = rejection(name, &edit);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn integer_matches_reject_invalid_arms_before_execution() {
    for (ty, arms, reason) in [
        ("usize", "0..=10 => 1, 9..20 => 0, _ => 1", "repeats 9..=10"),
        ("u8", "b'A' => 1, 0x41u8 => 0, _ => 1", "repeats 65"),
        (
            "u8",
            "0u8..127u8 => 1, 128u8..=255u8 => 0",
            "missing u8 value 127",
        ),
        ("u8", "0u8..256u8 => 1", "0u8..=255u8"),
        ("usize", "4..4 => 1, _ => 0", "empty integer range"),
        ("usize", "5..=4 => 1, _ => 0", "reversed integer range"),
        ("usize", "_ => 1, 4 => 0", "unreachable arm after"),
        ("usize", "_ => 1, _ => 0", "unreachable arm after"),
        ("u32", "0..=4294967295 => 1, _ => 0", "unreachable `_`"),
        ("Int", "1i64 => 1, _ => 0", "expected Int pattern"),
        ("usize", "-0 => 1, _ => 0", "expected usize pattern"),
        ("u8", "65 => 1, _ => 0", "expected u8 pattern"),
        ("u64", "0..1u32 => 1, _ => 0", "expected u64 pattern"),
        ("usize", "0..limit => 1, _ => 0", "use an `if` comparison"),
        ("usize", "limit => 1, _ => 0", "use an `if` comparison"),
        ("usize", "Limits.max => 1, _ => 0", "use an `if` comparison"),
        ("usize", "k: Int => 1, _ => 0", "use an `if` comparison"),
        ("usize", "", "missing usize value 0"),
        (
            "{ k: usize | k < 32 }",
            "0..32 => 1",
            "missing usize value 32",
        ),
        (
            "{ k: usize | k < 32 }",
            "0..32 => 1, _ => true",
            "same type",
        ),
    ] {
        let source = format!("fn f(n: {ty}, limit: usize) -> usize {{ match n {{ {arms} }} }}");
        let diagnostic = rejection("integer-match", &source);
        assert!(diagnostic.contains(reason), "{source}: {diagnostic}");
    }
}
