#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

const ALUNAN: &str = env!("CARGO_BIN_EXE_alunan");
const PILOT: &str = "examples/grep.alu";

fn run(command: &mut Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || stdin.write_all(input).unwrap());
        child.wait_with_output().unwrap()
    })
}

fn executable(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("native-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn native_grep_matches_the_reference_and_interpreter_at_both_optimization_levels() {
    let exe = executable("grep");
    let build = Command::new(ALUNAN)
        .args(["build", PILOT, "-o"])
        .arg(&exe)
        .arg("--trace")
        .output()
        .unwrap();
    let trace = String::from_utf8_lossy(&build.stderr);
    assert!(build.status.success(), "{trace}");
    assert!(trace.contains("alunan-opt") && trace.contains("macOS SDK"));
    let optimized_c = exe.with_file_name("grep-c");
    let build = Command::new(ALUNAN)
        .args(["build", "--backend", "c", PILOT, "-o"])
        .arg(&optimized_c)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", PILOT])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let unoptimized = exe.with_file_name("grep-O0");
    let build = run(
        Command::new("xcrun")
            .args(["clang", "-std=c11", "-O0", "-x", "c", "-", "-o"])
            .arg(&unoptimized),
        &dump.stdout,
    );
    assert!(build.status.success(), "{build:?}");
    for input in [
        &b""[..],
        b"quiet\n",
        b"bark\nark ark\noak\n",
        b"bark",
        b"ark\r\n",
        b"ark\0\n",
        b"ark\nark\n",
        b"ark\nbark",
        b"xxxxxxxarkyyyyyyy\n",
        b"ark\n\n\nark\xff\n",
        &[vec![b'x'; 8191], b"ark\n".to_vec()].concat(),
        &[vec![b'x'; 1_000_000], b"ark\n".to_vec()].concat(),
        &[vec![b'x'; 1_000_000], b"oak\n".to_vec()].concat(),
        &[vec![b'x'; 2_097_153], b"ark\n".to_vec()].concat(),
    ] {
        let reference = run(
            Command::new("grep")
                .env("LC_ALL", "C")
                .args(["-a", "-F", "ark"]),
            input,
        );
        for path in [&exe, &optimized_c, &unoptimized] {
            let native = run(Command::new(path).arg("ark"), input);
            assert_eq!(native, reference, "{path:?}, input length {}", input.len());
        }
    }
    for args in [&[][..], &["x", "y"], &[""], &["ark\n"], &["-"], &["ark"]] {
        let input: &[u8] = if args == ["-"] || args == ["ark"] {
            b"-\nark\0\xff\nbark"
        } else {
            b""
        };
        let interpreted = run(Command::new(ALUNAN).args(["run", PILOT]).args(args), input);
        for path in [&exe, &optimized_c, &unoptimized] {
            let native = run(Command::new(path).args(args), input);
            assert_eq!(native, interpreted, "{path:?}, {args:?}");
        }
    }
    fs::remove_file(unoptimized).unwrap();
    fs::remove_file(optimized_c).unwrap();
    fs::remove_file(exe).unwrap();
}

#[test]
fn sanitized_native_failures_release_before_diagnostics() {
    let dump = Command::new(ALUNAN)
        .args(["dump-c", PILOT])
        .output()
        .unwrap();
    assert!(dump.status.success());
    let source = String::from_utf8(dump.stdout).unwrap();
    let write = include_str!("../examples/grep.alu")
        .lines()
        .position(|line| line.contains("Output.line(line)?"))
        .unwrap()
        + 1;
    assert!(
        source
            .lines()
            .any(|line| line.contains(".op0(") && line.ends_with(&format!("// line {write}")))
    );
    let exe = executable("instrumented");
    let harness = format!(
        "#define main run_program\n{source}\n{}",
        include_str!("native_host.c")
    );
    sanitize(harness.as_bytes(), &exe);
    // Read limit, failing request, failing read, failing write, requests, writes.
    for (args, input, out, err) in [
        ("8 1 0 0 0 1", "ark\n", "ark\n", ""),
        ("1 1 0 0 1 0", "ark\n", "", "grep: out of memory\n"),
        ("1 2 0 0 2 0", "ark\n", "", "grep: out of memory\n"),
        ("8 0 2 0 1 0", "ark", "", "grep: read failed\n"),
        (
            "1 0 0 2 3 2",
            "ark\nark\nark\n",
            "ark\n",
            "grep: write failed\n",
        ),
        ("8 0 0 2 1 2", "ark\nbark", "ark\n", "grep: write failed\n"),
        (
            "8 0 0 0 3 1",
            "xxxxxxxarkyyyyyyy\n",
            "xxxxxxxarkyyyyyyy\n",
            "",
        ),
    ] {
        let result = run(
            Command::new(&exe).args(args.split_whitespace()),
            input.as_bytes(),
        );
        assert_eq!(
            result.status.code(),
            Some(if err.is_empty() { 0 } else { 2 }),
            "{args} {result:?}"
        );
        assert_eq!(result.stdout, out.as_bytes());
        assert_eq!(result.stderr, err.as_bytes());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn short_reads_do_not_consume_the_next_request() {
    use std::{fs::File, io::Seek};
    let exe = executable("read-count");
    let source = "tests/programs/read-count.alu";
    let path = exe.with_extension("input");
    fs::write(&path, vec![42u8; 10_000]).unwrap();
    assert!(
        Command::new(ALUNAN)
            .args(["build", source, "-o"])
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );
    let mut interpreted = Command::new(ALUNAN);
    interpreted.args(["run", source]);
    for mut cmd in [interpreted, Command::new(&exe)] {
        let mut file = File::open(&path).unwrap();
        let result = cmd.stdin(file.try_clone().unwrap()).output().unwrap();
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(file.stream_position().unwrap(), 8193);
    }
    fs::remove_file(exe).unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn large_fixed_arrays_remain_distinct_without_exhausting_the_stack() {
    let exe = executable("arrays");
    let path = exe.with_extension("alu");
    let mut source =
        String::from("use std::io::*; fn main(argv: &[Bytes]) -> Int needs Stdin, Stdout {");
    for i in 0..9 {
        source.push_str(&format!(
            "let mut a{i} = [{i}u8; 1048576]; discard Stdin.read(&mut a{i});"
        ));
    }
    for i in 0..9 {
        source.push_str(&format!("discard Stdout.line(&a{i}[0..1]);"));
    }
    source.push_str("0 }");
    fs::write(&path, source).unwrap();
    let result = Command::new(ALUNAN)
        .arg("build")
        .arg(&path)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let result = Command::new(&exe).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        result.stdout,
        (0..9).flat_map(|i| [i, b'\n']).collect::<Vec<_>>()
    );
    fs::remove_file(exe).unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn reentrant_arrays_restore_storage_after_each_return() {
    let exe = executable("reentrant");
    let path = exe.with_extension("alu");
    let source = include_str!("programs/reentrant.alu");
    for length in [524287, 524288, 1048576] {
        fs::write(&path, source.replace("1048576", &length.to_string())).unwrap();
        let dump = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&path)
            .output()
            .unwrap();
        assert!(dump.status.success(), "{dump:?}");
        sanitize(&dump.stdout, &exe);
        let result = Command::new(&exe).output().unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"B\nA\nB\nA\n");
    }
    fs::remove_file(exe).unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn native_local_handlers_forward_state_and_return_borrowed_bytes() {
    let exe = executable("local");
    for (source, expected) in [
        ("tests/programs/native-handler.alu", &b"abc\nabc\n"[..]),
        ("tests/programs/return-view.alu", b"aa\n"),
        ("tests/programs/aliases.alu", b""),
        ("tests/programs/suspension.alu", b"ready\n"),
        ("tests/programs/never.alu", b""),
        ("tests/programs/named-slices.alu", b"L\n!\nALXRY.\n"),
        ("tests/programs/copy-array.alu", b"ac\ndb\nab\n"),
        ("tests/programs/reentrant.alu", b"B\nA\nB\nA\n"),
    ] {
        let run = Command::new(ALUNAN).args(["run", source]).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, expected);
        let build = Command::new(ALUNAN)
            .args(["build", source, "-o"])
            .arg(&exe)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        assert_eq!(Command::new(&exe).output().unwrap(), run);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn conditional_borrows_read_the_selected_array_on_both_paths() {
    let exe = executable("conditional");
    for source in [
        "tests/programs/conditional-borrow.alu",
        "tests/programs/boolean-match.alu",
    ] {
        let build = Command::new(ALUNAN)
            .args(["build", source, "-o"])
            .arg(&exe)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        for (args, expected) in [(vec![], b"R\n"), (vec!["left"], b"L\n")] {
            let interpreted = Command::new(ALUNAN)
                .args(["run", source])
                .args(&args)
                .output()
                .unwrap();
            assert!(interpreted.status.success(), "{interpreted:?}");
            assert_eq!(interpreted.stdout, expected);
            assert_eq!(Command::new(&exe).args(args).output().unwrap(), interpreted);
        }
        fs::remove_file(&exe).unwrap();
    }
}

#[test]
fn compound_guards_short_circuit_before_reads_in_both_engines() {
    let source = "tests/programs/guard-and.alu";
    let exe = executable("guard");
    let build = Command::new(ALUNAN)
        .args(["build", source, "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    for (args, expected) in [
        (vec![], &b""[..]),
        (vec![""], b""),
        (vec!["data"], b"data\n"),
        (vec!["data", "extra"], b""),
    ] {
        let interpreted = Command::new(ALUNAN)
            .args(["run", source])
            .args(&args)
            .output()
            .unwrap();
        assert!(interpreted.status.success(), "{interpreted:?}");
        assert_eq!(interpreted.stdout, expected);
        assert_eq!(Command::new(&exe).args(args).output().unwrap(), interpreted);
    }
    fs::remove_file(exe).unwrap();
}

fn sanitize(source: &[u8], exe: &std::path::Path) {
    let build = run(
        Command::new("xcrun")
            .args([
                "clang",
                "-std=c11",
                "-O1",
                "-fsanitize=address,undefined",
                "-fno-sanitize-recover=all",
                "-x",
                "c",
                "-",
                "-o",
            ])
            .arg(exe),
        source,
    );
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
}

#[test]
fn subslices_of_empty_buffers_literals_arguments_and_stack_arrays() {
    let source = "tests/programs/subslice.alu";
    let exe = executable("subslice");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for arg in ["", "a", "abcd"] {
        let result = Command::new(&exe).arg(arg).output().unwrap();
        let interpreted = Command::new(ALUNAN)
            .args(["run", source, arg])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result, interpreted);
        assert!(result.stderr.is_empty());
        assert_eq!(
            result.stdout,
            format!("\nyx\nbc\n{}\n", arg.get(1..).unwrap_or("")).as_bytes()
        );
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn checked_offsets_preserve_the_failure_through_propagation() {
    let source = "tests/programs/checked-offsets.alu";
    let exe = executable("checked-offsets");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    let native = Command::new(&exe).output().unwrap();
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(
        native.stdout,
        b"last\nbounds\nbounds\noverflow\nbounds\nother\n"
    );
    assert!(native.stderr.is_empty());
    assert_eq!(native, interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn else_if_propagates_a_failed_test_before_running_the_fallback() {
    check_attempts("tests/programs/else-if-attempt.alu", "else-if-attempt", 3);
}

#[test]
fn nested_attempts_release_the_inner_owner_before_resuming() {
    check_attempts("tests/programs/attempt.alu", "attempts", 0);
}

#[test]
fn errdefer_releases_only_exited_native_error_scopes() {
    check_attempts("tests/programs/errdefer.alu", "errdefer", 3);
}

fn check_attempts(source: &str, name: &str, three: i32) {
    let exe = executable(name);
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let harness = format!(
        "#define main run_program\n{}\n{}",
        String::from_utf8(dump.stdout).unwrap(),
        include_str!("attempt_host.c")
    );
    sanitize(harness.as_bytes(), &exe);
    for (args, status) in [
        (["0", "2"], 0),
        (["0", "3"], three),
        (["0", "1"], 1),
        (["1", "2"], 2),
        (["2", "2"], 1),
    ] {
        let native = Command::new(&exe).args(args).output().unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(
            native.stdout,
            if status >= 2 { &b""[..] } else { b"outer\n" }
        );
        assert!(native.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn consuming_calls_release_the_transferred_native_owner_once() {
    let source = "tests/programs/move-buffer.alu";
    let exe = executable("transfer");
    sanitized_command(source, &exe);
    for (args, status) in [("8 0 0 0 1 1", 0), ("8 1 0 0 1 0", 1), ("8 0 0 1 1 1", 2)] {
        let native = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(
            native.stdout,
            if status == 0 { &b"sent\n"[..] } else { b"" }
        );
        assert!(native.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn returned_owners_do_not_point_to_the_callees_stack() {
    let source = "tests/programs/return-owner.alu";
    let exe = executable("returned");
    sanitized_command(source, &exe);
    for (fail, expected) in [
        ("0", &b"moved\nmoved\n"[..]),
        ("1", b"\nmoved\n"),
        ("2", b"moved\n\n"),
    ] {
        let native = Command::new(&exe)
            .env("ASAN_OPTIONS", "detect_stack_use_after_return=1")
            .args(["8", fail, "0", "0", "2", "2"])
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        assert_eq!(native.stdout, expected);
        assert!(native.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn owned_results_match_the_interpreter_under_allocation_and_output_failures() {
    let exe = executable("owned-results");
    for source in [
        "tests/programs/owned-result.alu",
        "tests/programs/map-err-owner.alu",
        "tests/programs/owned-match.alu",
        "tests/programs/panic.alu",
        "tests/programs/raise-owned.alu",
        "tests/programs/method-owned.alu",
        "tests/programs/borrow-pattern-owned.alu",
        "tests/programs/callback-owned.alu",
        "tests/programs/handler-owned.alu",
    ] {
        sanitized_command(source, &exe);
        let write_status = if source.ends_with("owned-match.alu") {
            0
        } else {
            2
        };
        for (args, status, expected) in [
            ("8 0 0 0 1 1", 0, &b"sent\n"[..]),
            ("8 1 0 0 1 0", 1, b""),
            ("8 0 0 1 1 1", write_status, b""),
            ("8 0 0 0 1 0 no-pattern", 3, b""),
        ] {
            let native = Command::new(&exe)
                .env("ASAN_OPTIONS", "detect_stack_use_after_return=1")
                .args(args.split_whitespace())
                .output()
                .unwrap();
            assert_eq!(native.status.code(), Some(status), "{source} {native:?}");
            assert_eq!(native.stdout, expected);
            assert!(native.stderr.is_empty());
        }
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn errdefer_join_releases_once_on_either_branch_or_allocation_failure() {
    let exe = executable("errdefer-join");
    sanitized_command("tests/programs/errdefer-join.alu", &exe);
    for (args, status, expected) in [
        ("8 0 0 0 1 1", 0, &b"one\n"[..]),
        ("8 0 0 0 2 1 long", 0, b"one two\n"),
        ("8 1 0 0 1 0 long", 1, b""),
        ("8 2 0 0 2 0 long", 1, b""),
    ] {
        let native = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stdout, expected);
        assert!(native.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

fn sanitized_command(source: &str, exe: &std::path::Path) {
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let harness = format!(
        "#define main run_program\n{}\n{}",
        String::from_utf8(dump.stdout).unwrap(),
        include_str!("native_host.c")
    );
    sanitize(harness.as_bytes(), exe);
}

#[test]
fn match_ownership_preserves_the_original_on_failed_growth() {
    let source = "tests/programs/borrow-result.alu";
    let exe = executable("borrow-result");
    sanitized_command(source, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(interpreted.status.success(), "{interpreted:?}");
    for (args, status, expected) in [
        ("8 0 0 0 2 2", 0, &b"one\none two\n"[..]),
        ("8 1 0 0 1 1", 1, b"empty\n"),
        ("8 2 0 0 2 2", 2, b"one\none\n"),
        ("8 0 0 1 2 2", 0, b"one two\n"),
    ] {
        let native = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stdout, expected);
        assert!(native.stderr.is_empty());
        if args == "8 0 0 0 2 2" {
            assert_eq!(native, interpreted);
        }
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn guarded_view_keeps_only_the_three_source_branches() {
    let source = "tests/programs/guarded-view.alu";
    let exe = executable("guarded-view");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = std::str::from_utf8(&dump.stdout)
        .unwrap()
        .split_once("// choose at line")
        .unwrap()
        .1;
    assert_eq!(c.matches("if (").count(), 3);
    sanitize(&dump.stdout, &exe);
    for (args, expected) in [(0, b"L\n"), (1, b"R\n"), (2, b"R\n")] {
        let args = vec!["x"; args];
        let run = Command::new(ALUNAN)
            .args(["run", source])
            .args(&args)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, expected);
        assert_eq!(Command::new(&exe).args(args).output().unwrap(), run);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn callback_effects_forward_typed_handlers_and_propagate_write_failure() {
    let exe = executable("callback");
    let source = "tests/programs/callback.alu";
    let run = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"sent\ndirect\n");
    let build = Command::new(ALUNAN)
        .args(["build", source, "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    assert_eq!(Command::new(&exe).output().unwrap(), run);
    for source in [
        "tests/programs/callback-result.alu",
        "tests/programs/callback-bound.alu",
    ] {
        sanitized_command(source, &exe);
        for (args, status, bytes) in [
            ("8 0 0 0 0 2", 0, &b"line\nline\n"[..]),
            ("8 0 0 1 0 1", 1, b""),
            ("8 0 0 2 0 2", 1, b"line\n"),
        ] {
            let native = Command::new(&exe)
                .args(args.split_whitespace())
                .output()
                .unwrap();
            assert_eq!(native.status.code(), Some(status), "{native:?}");
            assert_eq!(native.stdout, bytes);
            assert!(native.stderr.is_empty());
        }
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn callback_effects_release_the_captured_storage_after_failed_growth() {
    check_callback_growth("callback-allocator");
}

#[test]
fn callback_storage_releases_on_each_native_failure() {
    check_callback_growth("callback-storage");
}

fn check_callback_growth(name: &str) {
    let exe = executable(name);
    sanitized_command(&format!("tests/programs/{name}.alu"), &exe);
    for (args, status, bytes) in [
        ("8 0 0 0 2 1", 0, &b"one two\n"[..]),
        ("8 1 0 0 1 1", 1, b"\n"),
        ("8 2 0 0 2 1", 1, b"one\n"),
    ] {
        let native = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stdout, bytes);
        assert!(native.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn countdown_reuses_the_frame_and_preserves_caller_values() {
    let source = "tests/programs/countdown.alu";
    let exe = executable("countdown");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for (count, output) in [(0, &b""[..]), (1, b"even\n"), (2, b""), (3, b"even\n")] {
        let args = vec!["x"; count];
        let run = Command::new(ALUNAN)
            .args(["run", source])
            .args(&args)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, output);
        assert_eq!(Command::new(&exe).args(args).output().unwrap(), run);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn abort_skips_native_release_and_exit_hooks_while_a_read_error_returns() {
    let source = include_str!("programs/abort.alu");
    let exe = executable("abort");
    let path = exe.with_extension("alu");
    for (exit, status, events, output) in [
        ("abort();", 134, &b"A"[..], &b""[..]),
        ("return Err(ReadError.Failed);", 2, b"AFE", b"returned\n"),
    ] {
        fs::write(&path, source.replace("abort();", exit)).unwrap();
        let run = Command::new(ALUNAN).arg("run").arg(&path).output().unwrap();
        assert_eq!(run.status.code(), Some(status), "{run:?}");
        assert_eq!(run.stdout, output);
        assert!(run.stderr.is_empty());
        let build = Command::new(ALUNAN)
            .arg("build")
            .arg(&path)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        assert_eq!(Command::new(&exe).output().unwrap(), run);
        let dump = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&path)
            .output()
            .unwrap();
        assert!(dump.status.success(), "{dump:?}");
        let harness = format!(
            "#define main run_program\n{}\n{}",
            String::from_utf8(dump.stdout).unwrap(),
            include_str!("abort_host.c")
        );
        sanitize(harness.as_bytes(), &exe);
        let child = Command::new(&exe).output().unwrap();
        assert_eq!(child.status.code(), Some(status), "{child:?}");
        assert_eq!(child.stdout, output);
        assert_eq!(child.stderr, events);
    }
    fs::remove_file(exe).unwrap();
    fs::remove_file(path).unwrap();
}

fn compare_statuses(name: &str, statuses: &[i32]) {
    let source = format!("tests/programs/{name}.alu");
    compare_file_statuses(name, &source, statuses);
}

fn compare_file_statuses(name: &str, source: &str, statuses: &[i32]) {
    let exe = executable(name);
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for (count, &status) in statuses.iter().enumerate() {
        let args = vec!["x"; count];
        let interpreted = Command::new(ALUNAN)
            .args(["run", source])
            .args(&args)
            .output()
            .unwrap();
        let native = Command::new(&exe).args(args).output().unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert!(
            native.stdout.is_empty() && native.stderr.is_empty(),
            "{native:?}"
        );
        assert_eq!(interpreted, native);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn nested_result_preserves_both_errors_of_the_same_type() {
    compare_statuses("nested-result", &[1, 2, 0]);
}

#[test]
fn panic_recovery_preserves_equal_returned_and_raised_codes_across_attempt() {
    compare_statuses("panic-mixed", &[1, 2, 0]);
}

#[test]
fn panic_and_result_report_the_same_failing_depth() {
    for case in ["panic-depth", "result-depth"] {
        compare_statuses(case, &[1, 2, 3, 0]);
    }
}

#[test]
fn enum_error_members_preserve_variants_across_widening() {
    compare_statuses("enum-error", &[1, 2, 3, 4, 0]);
}

#[test]
fn typed_raise_dispatches_to_the_nearest_exact_catch() {
    compare_statuses("raise", &[1, 2, 3, 0]);
    compare_statuses("raise-mixed", &[1, 2, 0]);
    compare_statuses("raise-nearest", &[1, 0]);
}

#[test]
fn typed_raise_checks_patterns_before_the_panic_site() {
    for name in ["raise-classify", "result-classify"] {
        let path = format!("tests/programs/{name}.alu");
        let binary = executable(name);
        let source = Command::new(ALUNAN)
            .args(["dump-c", &path])
            .output()
            .unwrap();
        assert!(source.status.success(), "{source:?}");
        sanitize(&source.stdout, &binary);
        for (args, status) in [
            (&["", "broken"][..], 1),
            (&["a\nb", "broken"], 2),
            (&["ark"], 0),
            (&["#"], 4),
            (&["#", "broken"], 3),
        ] {
            let native = Command::new(&binary).args(args).output().unwrap();
            let interpreted = Command::new(ALUNAN)
                .args(["run", &path])
                .args(args)
                .output()
                .unwrap();
            assert_eq!(native.status.code(), Some(status), "{native:?}");
            assert!(native.stdout.is_empty() && native.stderr.is_empty());
            assert_eq!(native, interpreted);
        }
        fs::remove_file(binary).unwrap();
    }
}

#[test]
fn callback_exit_specializes_forwarders_and_erases_the_pure_path() {
    compare_statuses("callback-raise", &[1, 2, 3, 0]);
    let dump = Command::new(ALUNAN)
        .args(["dump-c", "tests/programs/callback-raise.alu"])
        .output()
        .unwrap();
    assert!(dump.status.success());
    let c = String::from_utf8(dump.stdout).unwrap();
    for helper in ["visit", "forward"] {
        let checks = c
            .split(&format!("// {helper} at line"))
            .skip(1)
            .map(|s| {
                s.split_once("\n}")
                    .unwrap()
                    .0
                    .matches(".error != OK")
                    .count()
            })
            .collect::<Vec<_>>();
        assert_eq!(checks, [0, 1, 1], "{helper}");
    }
}

#[test]
fn handoff_releases_once_before_native_abort() {
    let exe = executable("handoff");
    let source = "tests/programs/handoff.alu";
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let harness = format!(
        "#define main run_program\n{}\n{}",
        String::from_utf8(dump.stdout).unwrap(),
        include_str!("abort_host.c")
    );
    sanitize(harness.as_bytes(), &exe);
    for args in [vec![], vec!["local"]] {
        let interpreted = Command::new(ALUNAN)
            .args(["run", source])
            .args(&args)
            .output()
            .unwrap();
        let native = Command::new(&exe).args(args).output().unwrap();
        assert_eq!(native.status.code(), Some(134));
        assert_eq!(native.status, interpreted.status);
        assert!(
            native.stdout.is_empty()
                && interpreted.stdout.is_empty()
                && interpreted.stderr.is_empty()
        );
        assert_eq!(native.stderr, b"AF");
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn disjoint_writes_change_the_original_array_without_runtime_overlap_checks() {
    let source = "tests/programs/adjacent-write.alu";
    let exe = executable("disjoint-write");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let code = std::str::from_utf8(&dump.stdout).unwrap();
    let function = code
        .split("static ")
        .find(|s| s.contains("f0(") && s.contains("goto "))
        .unwrap();
    assert_eq!(function.matches("if (").count(), 2, "{function}");
    sanitize(&dump.stdout, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert_eq!(interpreted.stdout, b"..\n!\n\n..XZY\n\n.\n\n!.XZY\n");
    assert!(interpreted.status.success());
    assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn mutable_slices_change_only_the_requested_bytes_in_both_engines() {
    let source = "tests/programs/split-input.alu";
    let exe = executable("split-input");
    sanitized_command(source, &exe);
    for (input, expected) in [
        (
            b"abcdef".as_slice(),
            b".L.R....\nR.\nabcd\n.R.abcd.\n".as_slice(),
        ),
        (b"\x00\xff", b".L.R....\nR.\n\x00\xff\n.R.\x00\xff...\n"),
        (b"", b".L.R....\nR.\n\n.R.R....\n"),
    ] {
        let interpreted = run(Command::new(ALUNAN).args(["run", source]), input);
        assert!(interpreted.status.success(), "{interpreted:?}");
        assert_eq!(interpreted.stdout, expected);
        let native = run(
            Command::new(&exe).args(["8", "0", "0", "0", "0", "4"]),
            input,
        );
        assert_eq!(native, interpreted);
    }
    let failure = Command::new(&exe)
        .args(["8", "0", "1", "0", "0", "2"])
        .output()
        .unwrap();
    assert_eq!(failure.status.code(), Some(2));
    assert_eq!(failure.stdout, b".L.R....\n.R.R....\n");
    assert!(failure.stderr.is_empty());
    let source = "tests/programs/split-indices.alu";
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let code = std::str::from_utf8(&dump.stdout).unwrap();
    let swap = code
        .split("// swapAt at line")
        .nth(1)
        .unwrap()
        .split("// main at line")
        .next()
        .unwrap();
    assert_eq!(swap.matches("if (").count(), 3, "{swap}");
    sanitize(&dump.stdout, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(interpreted.status.success());
    assert_eq!(interpreted.stdout, b".R.L\n.L.R\n");
    assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn byte_references_pass_one_pointer_and_swap_without_runtime_checks() {
    let source = "tests/programs/byte-swap.alu";
    let exe = executable("byte-swap");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let code = std::str::from_utf8(&dump.stdout).unwrap();
    let swap = code
        .split("// swap at line")
        .nth(1)
        .unwrap()
        .split("// equal at line")
        .next()
        .unwrap();
    assert_eq!(swap.matches("uint8_t *").count(), 2, "{swap}");
    assert_eq!(swap.matches(" = *").count(), 2, "{swap}");
    assert_eq!(swap.matches("    *").count(), 2, "{swap}");
    assert!(!swap.contains("if (") && !swap.contains(".len"), "{swap}");
    sanitize(&dump.stdout, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert_eq!(interpreted.stdout, b".R.L.\n.L.R.\n");
    assert!(interpreted.status.success());
    assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn byte_reference_ptr_keeps_only_the_source_length_guards() {
    let source = "tests/programs/first-byte.alu";
    let exe = executable("first-byte");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let code = std::str::from_utf8(&dump.stdout).unwrap();
    let copy = code
        .split("// copyFirst at line")
        .nth(1)
        .unwrap()
        .split("// replace at line")
        .next()
        .unwrap();
    assert_eq!(copy.matches("if (").count(), 2, "{copy}");
    assert_eq!(copy.matches(".data;").count(), 2, "{copy}");
    sanitize(&dump.stdout, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert_eq!(interpreted.stdout, b"BaCDC\n");
    assert!(interpreted.status.success());
    assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn refinement_aliases_erase_to_the_same_c_as_inline_bounds() {
    let file = "tests/programs/count-bounds.alu";
    let source = fs::read_to_string(file).unwrap();
    let mut inline = format!(
        "use std::io::*;\n\n\n\n{}",
        source.splitn(5, '\n').last().unwrap()
    );
    for name in ["into.len()", "dst.len()", "n", "0"] {
        inline = inline.replace(
            &format!("AtMost({name})"),
            &format!("{{ v: usize | v <= {name} }}"),
        );
    }
    for name in ["bytes.len()", "length"] {
        inline = inline.replace(
            &format!("IndexBelow({name})"),
            &format!("{{ v: usize | v < {name} }}"),
        );
    }
    let exe = executable("counts");
    let expanded = exe.with_extension("alu");
    fs::write(&expanded, inline).unwrap();
    let dump = |path: &std::path::Path| {
        let out = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let code = dump(file.as_ref());
    assert_eq!(code, dump(&expanded));
    let access = code
        .split("// byteAt at line")
        .nth(1)
        .unwrap()
        .split("// firstIndex at line")
        .next()
        .unwrap();
    assert!(!access.contains("if ("));
    sanitize(code.as_bytes(), &exe);
    let interpreted = Command::new(ALUNAN).args(["run", file]).output().unwrap();
    assert_eq!(interpreted.stdout, b"full\n");
    assert!(interpreted.status.success());
    assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    fs::remove_file(exe).unwrap();
    fs::remove_file(expanded).unwrap();
}

#[test]
fn reusable_indices_validate_once_and_use_the_offset_twice() {
    let file = "tests/programs/reusable-indices.alu";
    let exe = executable("columns");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", file])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let code = std::str::from_utf8(&dump.stdout).unwrap();
    let checks = code
        .split("// checkIndex at line")
        .nth(1)
        .unwrap()
        .split("// show at line")
        .next()
        .unwrap();
    assert_eq!(checks.matches(" < ").count(), 1);
    let access = checks.split("// byteAt at line").nth(1).unwrap();
    assert_eq!(access.matches("if (").count(), 1);
    assert!(access.contains(".error != OK"));
    assert_eq!(access.matches(" = f1(").count(), 2);
    sanitize(&dump.stdout, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", file]).output().unwrap();
    assert!(interpreted.status.success());
    assert_eq!(interpreted.stdout, b"same\nbounds\nbounds\n");
    assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn slice_results_share_caller_storage_without_a_runtime_overlap_test() {
    let source = include_str!("programs/split-result.alu");
    let exe = executable("split-result");
    let file = exe.with_extension("alu");
    for (program, expected) in [
        (source.to_owned(), &b"ab\ncdef\nRdef\n<LBRdef>\n"[..]),
        (
            source.replace("1..7], 2", "1..7], 6"),
            b"abcdef\n\n\n<LBcdef>\n",
        ),
        (
            source
                .replace("1..7], 2", "1..1], 0")
                .replace("left[1] = b'!';", ""),
            b"\n\n\n<aBcdef>\n",
        ),
    ] {
        fs::write(&file, &program).unwrap();
        let dump = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&file)
            .output()
            .unwrap();
        assert!(
            dump.status.success(),
            "{}",
            String::from_utf8_lossy(&dump.stderr)
        );
        let code = std::str::from_utf8(&dump.stdout).unwrap();
        let split = code
            .split("// splitAt at line")
            .nth(1)
            .unwrap()
            .split("// useBoth at line")
            .next()
            .unwrap();
        assert!(
            split.contains("SlicePair") && !split.contains("if ("),
            "{split}"
        );
        sanitize(&dump.stdout, &exe);
        let interpreted = Command::new(ALUNAN).arg("run").arg(&file).output().unwrap();
        assert_eq!(interpreted.stdout, expected);
        assert!(interpreted.status.success());
        assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    }
    fs::remove_file(exe).unwrap();
    fs::remove_file(file).unwrap();
}

#[test]
fn byte_catch_releases_a_shared_borrow_after_panic_and_success() {
    let source = "tests/programs/panic-shared-byte.alu";
    let exe = executable("panic-byte");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success());
    sanitize(&dump.stdout, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(interpreted.status.success());
    assert_eq!(interpreted.stdout, b"a\n");
    assert_eq!(Command::new(&exe).output().unwrap(), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn handler_exits_preserve_exact_catches_and_nested_result_tags() {
    let exe = executable("handler-exits");
    for (file, statuses) in [
        ("tests/programs/handler-exits.alu", [1, 2, 0, 3]),
        ("tests/programs/handler-mixed.alu", [1, 2, 0, 0]),
    ] {
        let dump = Command::new(ALUNAN)
            .args(["dump-c", file])
            .output()
            .unwrap();
        assert!(dump.status.success(), "{dump:?}");
        sanitize(&dump.stdout, &exe);
        for (n, status) in statuses.into_iter().enumerate() {
            let args = vec!["x"; n];
            let interpreted = Command::new(ALUNAN)
                .args(["run", file])
                .args(&args)
                .output()
                .unwrap();
            assert_eq!(interpreted.status.code(), Some(status), "{interpreted:?}");
            assert!(interpreted.stdout.is_empty() && interpreted.stderr.is_empty());
            assert_eq!(Command::new(&exe).args(args).output().unwrap(), interpreted);
        }
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn pure_bounds_check_both_arms_of_a_minimum_with_no_runtime_contract() {
    let source = "tests/programs/minimum.alu";
    let exe = executable("minimum");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for count in 0..=4 {
        let args = vec!["x"; count];
        let reference = run(Command::new(ALUNAN).args(["run", source]).args(&args), b"");
        assert!(reference.status.success());
        let mut bytes = b"abc"[..(count + 1).min(3)].to_vec();
        bytes.push(b'\n');
        assert_eq!(reference.stdout, bytes);
        assert_eq!(run(Command::new(&exe).args(args), b""), reference);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn pure_bounds_emit_only_the_call_written_in_the_guard() {
    let source = include_str!("programs/pure-bounds.alu");
    let direct = include_str!("programs/weak-bound.alu").replace(
        "n <= src.len() && n <= dst.len()",
        "n <= min(src.len(), dst.len())",
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copy.alu");
    let exe = dir.path().join("copy");
    for (text, calls) in [(source, 0), (direct.as_str(), 1)] {
        fs::write(&path, text).unwrap();
        let dump = |name| {
            let out = Command::new(ALUNAN).arg(name).arg(&path).output().unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        let c = dump("dump-c");
        assert_eq!(dump("dump-ir").matches("call min#").count(), calls);
        assert_eq!(c.matches(" = f0(").count(), calls);
        assert_eq!(c.contains("// min at line"), calls == 1);
        sanitize(c.as_bytes(), &exe);
        for (n, expected) in [b"a..\n", b"ab.\n", b"abc\n", b"...\n"]
            .into_iter()
            .enumerate()
        {
            let args = vec!["a"; n];
            let interpreted = run(Command::new(ALUNAN).arg("run").arg(&path).args(&args), b"");
            assert!(interpreted.status.success());
            assert_eq!(interpreted.stdout, expected);
            assert_eq!(run(Command::new(&exe).args(args), b""), interpreted);
        }
    }
}

#[test]
fn literal_bounds_match_the_ordinary_call_and_erase_the_proof_call() {
    let source = "tests/programs/literal-bound.alu";
    let dump = Command::new(ALUNAN)
        .args(["dump-ir", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    assert_eq!(
        String::from_utf8(dump.stdout)
            .unwrap()
            .matches("call room#")
            .count(),
        1
    );
    let exe = executable("literal");
    let build = Command::new(ALUNAN)
        .args(["build", source, "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let interpreted = run(Command::new(ALUNAN).args(["run", source]), b"");
    assert!(interpreted.status.success());
    assert_eq!(interpreted.stdout, b"abc\n");
    assert_eq!(run(&mut Command::new(&exe), b""), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn utf8_views_preserve_nul_combining_marks_and_multibyte_literals() {
    let source = "tests/programs/text-literal.alu";
    let exe = executable("text-literal");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    let interpreted = run(Command::new(ALUNAN).args(["run", source]), b"");
    assert!(interpreted.status.success(), "{interpreted:?}");
    assert_eq!(
        interpreted.stdout,
        b"caf\xc3\xa9\ne\xcc\x81\0//\xc3\xa9\n\n"
    );
    assert_eq!(run(&mut Command::new(&exe), b""), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn utf8_views_return_the_prefix_offset_and_distinguish_incomplete_input() {
    let source = "tests/programs/utf8.alu";
    let exe = executable("utf8");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for (input, status) in [
        (&b"caf\xC3\xA9"[..], 0),
        (b"", 0),
        (b"\x00\xF4\x8F\xBF\xBF", 0),
        (b"\xA9", 1),
        (b"ark\xFF\n", 2),
        (b"caf\xC3", 3),
        (b"\xE1\x80", 4),
        (b"\xED\xA0", 1),
        (b"\xF4\x90", 1),
        (b"x\xC0\x80", 2),
    ] {
        let interpreted = run(Command::new(ALUNAN).args(["run", source]), input);
        assert_eq!(interpreted.status.code(), Some(status), "{interpreted:?}");
        assert_eq!(
            interpreted.stdout,
            if status == 0 {
                [input, b"\n"].concat()
            } else {
                vec![]
            }
        );
        assert!(interpreted.stderr.is_empty());
        assert_eq!(run(&mut Command::new(&exe), input), interpreted);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn utf8_views_native_validator_agrees_with_rust_on_pairs_and_multibyte_boundaries() {
    let dump = Command::new(ALUNAN)
        .args(["dump-c", "tests/programs/utf8.alu"])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let harness = format!(
        "#define main guest\n{}\n{}",
        String::from_utf8(dump.stdout).unwrap(),
        r#"
#undef main
#include <stdio.h>
#include <assert.h>
int main(void) {
    int len;
    uint8_t data[8];
    while ((len = getchar()) != EOF) {
        assert(len <= 8 && fread(data,1,len,stdin)==(size_t)len);
        TextResult r = validate_utf8((Bytes){data,len});
        if (r.error == OK) {
            assert(r.text.data == data && r.text.len == (size_t)len);
            putchar(0);
        } else {
            assert(r.error == UTF8_INVALID || r.error == UTF8_INCOMPLETE);
            putchar(1 + r.value + (r.error == UTF8_INCOMPLETE ? 64 : 0));
        }
    }
}
"#
    );
    let exe = executable("utf8-boundaries");
    sanitize(harness.as_bytes(), &exe);
    let mut cases = vec![];
    let mut expected = vec![];
    let mut add = |bytes: &[u8]| {
        cases.push(bytes.len() as u8);
        cases.extend(bytes);
        expected.push(std::str::from_utf8(bytes).map_or_else(
            |e| 1 + e.valid_up_to() as u8 + 64 * u8::from(e.error_len().is_none()),
            |_| 0,
        ));
    };
    add(b"");
    for a in 0..=255 {
        add(&[a]);
        for b in 0..=255 {
            add(&[a, b]);
        }
    }
    let edges = [0, 0x7f, 0x80, 0x8f, 0x90, 0x9f, 0xa0, 0xbf, 0xc0, 0xff];
    for lead in 0xc0..=0xf5 {
        for a in edges {
            for b in edges {
                add(&[b'x', lead, a, b]);
                for c in edges {
                    add(&[b'x', lead, a, b, c]);
                }
            }
        }
    }
    let out = run(&mut Command::new(&exe), &cases);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout.len(), expected.len());
    for (i, (a, b)) in out.stdout.iter().zip(expected).enumerate() {
        assert_eq!(*a, b, "case {i}");
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn text_search_distinguishes_empty_matches_from_absent_or_invalid_ranges() {
    let source = "tests/programs/text-search.alu";
    let exe = executable("text-search");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    assert!(!String::from_utf8_lossy(&dump.stdout).contains("validate_utf8("));
    sanitize(&dump.stdout, &exe);
    let interpreted = run(Command::new(ALUNAN).args(["run", source]), b"");
    assert!(interpreted.status.success(), "{interpreted:?}");
    assert_eq!(
        interpreted.stdout,
        b"\xc3\xa9\n\n-\n-\n-\n-\n\xc3\xa9\n-\n\n\0b\n\na\n"
    );
    assert_eq!(run(&mut Command::new(&exe), b""), interpreted);
    fs::remove_file(exe).unwrap();
}

#[test]
fn text_search_keeps_only_the_source_until_output_and_handles_each_failure() {
    let exe = executable("search-owner");
    let source = "tests/programs/text-search-owner.alu";
    sanitized_command(source, &exe);
    for (args, status, expected) in [
        ("8 0 0 0 2 1", 0, &b"\xc3\xa9\n"[..]),
        ("8 1 0 0 1 0", 2, b""),
        ("8 2 0 0 2 0", 2, b""),
        ("8 0 0 1 2 1", 3, b""),
    ] {
        let out = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert_eq!(out.stdout, expected);
        assert!(out.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn owned_strings_match_the_interpreter_and_clean_up_on_native_failures() {
    let exe = executable("owned-strings");
    for (program, cases) in [
        (
            "concat",
            &[
                ("8 0 0 0 1 1", 0, "grep: café\n", 11),
                ("8 1 0 0 1 0", 1, "", 11),
                ("8 0 0 1 1 1", 2, "", 11),
            ][..],
        ),
        (
            "append",
            &[
                ("8 0 0 0 2 1", 0, "grep: café\n", 6),
                ("8 1 0 0 1 0", 1, "", 6),
                ("8 2 0 0 2 0", 1, "", 6),
                ("8 0 0 1 2 1", 2, "", 6),
            ],
        ),
        (
            "capacity",
            &[
                ("8 0 0 0 2 2", 0, "grep: \ngrep: é\n", 7),
                ("8 2 0 0 2 2", 1, "grep: \ngrep: \n", 7),
                ("8 0 0 0 1 1 no-pattern", 0, "grep: é\n", 8),
                ("8 0 0 2 2 2", 2, "grep: \n", 7),
            ],
        ),
        ("empty", &[("8 1 0 0 0 2", 0, "\né\n", 0)]),
    ] {
        let source = format!("tests/programs/string-{program}.alu");
        sanitized_command(&source, &exe);
        for &(args, status, expected, first_size) in cases {
            let native = Command::new(&exe)
                .env("ASAN_OPTIONS", "detect_stack_use_after_return=1")
                .env("ALUNAN_TEST_FIRST_SIZE", first_size.to_string())
                .args(args.split_whitespace())
                .output()
                .unwrap();
            assert_eq!(
                native.status.code(),
                Some(status),
                "{source} {args} {native:?}"
            );
            assert_eq!(native.stdout, expected.as_bytes());
            assert!(native.stderr.is_empty(), "{native:?}");
            if status == 0 {
                let mut command = Command::new(ALUNAN);
                command.args(["run", &source]);
                if !args.ends_with("no-pattern") {
                    command.arg("ark");
                }
                assert_eq!(native, command.output().unwrap());
            }
        }
    }
    fs::remove_file(exe).unwrap();
}

fn compare_sanitized_program(name: &str, expected: &str) {
    let src = format!("tests/programs/{name}.alu");
    let exe = executable(name);
    let dump = Command::new(ALUNAN)
        .args(["dump-c", &src])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    let reference = run(Command::new(ALUNAN).args(["run", &src]), b"");
    assert!(reference.status.success(), "{reference:?}");
    assert_eq!(reference.stdout, expected.as_bytes());
    assert_eq!(run(&mut Command::new(&exe), b""), reference);
    fs::remove_file(exe).unwrap();
}

#[test]
fn matcher_and_emit_use_separate_typed_providers_and_forward_text_loans() {
    compare_sanitized_program("emit", "found\n");
    compare_sanitized_program("echo-text", "aa\n");
}

#[test]
fn nominal_structs_preserve_the_payload_and_loan_in_both_engines() {
    compare_sanitized_program("line-number", "");
    compare_sanitized_program("struct-view", "aa\naa\n");
}

#[test]
fn matcher_and_emit_choose_the_implementation_before_execution() {
    compare_sanitized_program("matcher", "");
    let src = "tests/programs/matcher-view.alu";
    let exe = executable("matcher-view");
    let dump = Command::new(ALUNAN).args(["dump-c", src]).output().unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for arg in ["aa", "ab", "", "aaa", "a", "é"] {
        let reference = run(Command::new(ALUNAN).args(["run", src, arg]), b"");
        assert!(reference.status.success(), "{reference:?}");
        assert_eq!(
            reference.stdout,
            if arg == "aa" { &b"aa\n"[..] } else { b"" }
        );
        assert_eq!(run(Command::new(&exe).arg(arg), b""), reference);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn library_policies_use_the_field_proof_in_functions_and_trait_methods() {
    compare_sanitized_program("positive-id", "");
    compare_sanitized_program("refined-word", "ark\n");
}

#[test]
fn result_pairs_keep_both_writes_and_both_typed_payloads() {
    compare_sanitized_program("try-both", "two\n");
    compare_sanitized_program("pair-values", "");
}

#[test]
fn map_err_preserves_source_payloads_and_skips_later_requests() {
    compare_sanitized_program("map-err-raise", "");
    compare_sanitized_program("map-err-borrow", "");
    let source = "tests/programs/map-err.alu";
    let exe = executable("map-err");
    sanitized_command(source, &exe);
    for (input, args, code) in [
        (&b"line"[..], "128 0 0 0 0 1", 0),
        (b"", "128 0 1 0 0 0", 1),
        (b"line", "128 0 0 1 0 1", 2),
        (b"abc\xf0\x9f", "128 0 0 0 0 0", 3),
        (b"\xe2", "128 0 0 0 0 0", 4),
        (b"\xff", "128 0 0 0 0 0", 5),
        (b"abc\xff", "128 0 0 0 0 0", 6),
    ] {
        let out = run(Command::new(&exe).args(args.split_whitespace()), input);
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        assert_eq!(out.stdout, if code == 0 { &b"line\n"[..] } else { b"" });
        assert!(out.stderr.is_empty(), "{out:?}");
        if !matches!(code, 1 | 2) {
            assert_eq!(out, run(Command::new(ALUNAN).args(["run", source]), input));
        }
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn compound_guards_check_the_right_operand_only_after_a_false_left_operand() {
    let source = "tests/programs/guard-or.alu";
    let exe = executable("guard-or");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for (args, code, expected) in [
        (vec![], 0, &b""[..]),
        (vec![""], 0, b""),
        (vec!["#skip"], 1, b""),
        (vec!["line"], 0, b"line\n"),
        (vec!["line", "extra"], 0, b"fallback\nline\n"),
    ] {
        let reference = Command::new(ALUNAN)
            .args(["run", source])
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(reference.status.code(), Some(code), "{reference:?}");
        assert_eq!(reference.stdout, expected);
        assert!(reference.stderr.is_empty());
        assert_eq!(Command::new(&exe).args(args).output().unwrap(), reference);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn literal_predicates_need_no_runtime_validation() {
    compare_sanitized_program("literal-repeat", "abc\nabc\nabc\n");
    compare_sanitized_program("literal-pattern", "one\ntwo\nthree\n");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", "tests/programs/literal-pattern.alu"])
        .output()
        .unwrap();
    assert!(dump.status.success());
    let code = String::from_utf8(dump.stdout).unwrap();
    assert!(code.contains("// display at line"));
    assert!(!code.contains("// valid at line") && !code.contains("// hasNewline at line"));
}

#[test]
fn returned_predicates_preserve_a_guard_or_fallback_across_handlers_and_callbacks() {
    compare_sanitized_program("returned-pattern", "aa\nfallback\n");
}

#[test]
fn checked_paths_count_dynamic_matches_before_and_after_a_rule_edit() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("rule.alu");
    let exe = dir.path().join("rule");
    let source = include_str!("programs/shared-rule.alu");
    for (program, same) in [
        (source.to_owned(), true),
        (
            source.replace("startsWith(raw, b'a')", "startsWith(raw, b's')"),
            false,
        ),
    ] {
        fs::write(&src, program).unwrap();
        count_matcher_calls(&src, &exe, "startsWith");
        for arg in ["api/hits.log", "security/hits.log", ""] {
            let reference = Command::new(ALUNAN)
                .arg("run")
                .arg(&src)
                .arg(arg)
                .output()
                .unwrap();
            let first = arg.starts_with('a');
            let accepted = first && same;
            assert_eq!(reference.status.code(), Some(if accepted { 0 } else { 1 }));
            assert_eq!(
                reference.stdout,
                if accepted {
                    &b"api/hits.log\napi/hits.log\n"[..]
                } else {
                    b""
                }
            );
            assert!(reference.stderr.is_empty());
            let actual = Command::new(&exe).arg(arg).output().unwrap();
            assert_eq!(actual.status, reference.status);
            assert_eq!(actual.stdout, reference.stdout);
            assert_eq!(
                actual.stderr,
                if first && !same { &b"MM"[..] } else { b"M" }
            );
        }
    }
}

#[test]
fn merged_predicates_choose_literals_and_guarded_arguments_in_both_engines() {
    let source = "tests/programs/merged-pattern.alu";
    let exe = executable("merged-pattern");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for (arg, expected) in [
        ("ark", "first\nark\nark\n"),
        ("", "empty\nfallback\nother\n"),
        ("#x", "first\nfallback\nother\n"),
    ] {
        let reference = Command::new(ALUNAN)
            .args(["run", source, arg])
            .output()
            .unwrap();
        assert!(reference.status.success(), "{reference:?}");
        assert_eq!(reference.stdout, expected.as_bytes());
        assert_eq!(Command::new(&exe).arg(arg).output().unwrap(), reference);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn work_count_preserves_int_through_attempt_and_result_pair() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("count.alu");
    let exe = dir.path().join("count");
    let count = include_str!("programs/work-count.alu");
    let max = count.replace("Ok(7)", "Ok(9223372036854775807)").replace(
        "Ok(n) => n,",
        "Ok(n) => match n == 9223372036854775807 { true => 7, false => 3 },",
    );
    for text in [count, &max] {
        fs::write(&src, text).unwrap();
        let dump = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&src)
            .output()
            .unwrap();
        assert!(dump.status.success(), "{dump:?}");
        sanitize(&dump.stdout, &exe);
        for (args, code) in [(&[][..], 7), (&["fail"][..], 2)] {
            let reference = Command::new(ALUNAN)
                .arg("run")
                .arg(&src)
                .args(args)
                .output()
                .unwrap();
            assert_eq!(reference.status.code(), Some(code), "{reference:?}");
            assert!(reference.stdout.is_empty() && reference.stderr.is_empty());
            assert_eq!(Command::new(&exe).args(args).output().unwrap(), reference);
        }
    }
}

#[test]
fn paired_errors_keep_both_fields_across_result_shapes_and_nested_catches() {
    compare_sanitized_program("work-cleanup", "");
    compare_sanitized_program("paired-forward", "");
    compare_sanitized_program("paired-catch", "");
}

#[test]
fn paired_errors_keep_cleanup_balanced_on_successful_and_failed_allocations() {
    let exe = executable("paired-buffer");
    sanitized_command("tests/programs/paired-buffer.alu", &exe);
    for (args, code) in [
        ("8 0 0 0 1 0 no-pattern", 0),
        ("8 0 0 0 1 0", 2),
        ("8 1 0 0 1 0", 1),
    ] {
        let output = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn finish_outcomes_preserve_counts_and_same_type_failures_and_close_exactly_once() {
    compare_sanitized_program("finish", "");
    compare_sanitized_program("finish-count", "");
}

#[test]
fn finish_owned_and_finish_record_result_transfer_balances_work_cleanup_and_growth_failures() {
    let completed = &[
        ("8 0 0 0 1 1 no-pattern", 0, "sent\n"),
        ("8 1 0 0 1 0 no-pattern", 1, ""),
        ("8 0 0 0 1 1", 2, "sent\n"),
        ("8 1 0 0 1 0", 3, ""),
        ("8 0 0 1 1 1", 2, ""),
    ][..];
    for (program, size, cases) in [
        ("finish-owned", "4", completed),
        ("nested-cause-owned", "4", completed),
        ("finish-record", "4", completed),
        (
            "result-transfer",
            "7",
            &[
                ("8 0 0 0 1 1 no-pattern", 0, "pending\n"),
                ("8 1 0 0 1 0 no-pattern", 1, ""),
                ("8 0 0 0 1 1", 2, "\n"),
                ("8 1 0 0 1 0", 3, ""),
                ("8 0 0 1 1 1", 2, ""),
            ][..],
        ),
        (
            "finish-string",
            "5",
            &[
                ("8 0 0 0 2 2", 0, "café\ncafé!\n"),
                ("8 1 0 0 1 1", 1, "\n"),
                ("8 2 0 0 2 2", 2, "café\ncafé\n"),
                ("8 0 0 2 2 2", 0, "café\n"),
            ][..],
        ),
    ] {
        let exe = executable(program);
        let source = format!("tests/programs/{program}.alu");
        sanitized_command(&source, &exe);
        let reference = Command::new(ALUNAN)
            .args(["run", &source])
            .output()
            .unwrap();
        assert!(reference.status.success(), "{reference:?}");
        for &(args, code, expected) in cases {
            let output = Command::new(&exe)
                .env("ALUNAN_TEST_FIRST_SIZE", size)
                .args(args.split_whitespace())
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(code), "{output:?}");
            assert_eq!(output.stdout, expected.as_bytes());
            assert!(output.stderr.is_empty());
            if code == 0 && args.starts_with("8 0 0 0 ") {
                assert_eq!(output.stdout, reference.stdout);
            }
        }
        fs::remove_file(exe).unwrap();
    }
}

#[test]
fn record_fields_preserve_constructor_order_proofs_and_shared_views() {
    compare_sanitized_program("record-fields", "label\nmarked\nhit\naa\naa\n");
    compare_sanitized_program("record-guard", "");
    compare_sanitized_program("record-proofs", "checked\nchecked\nword\nword\na\n");
}

#[test]
fn typed_remainders_preserve_selected_proofs_layout_and_loans() {
    compare_sanitized_program("typed-remainders", "log\nneedle\nneedle\n");
    compare_sanitized_program("remainder-views", "b\n");
}

#[test]
fn owned_remainder_keeps_headers_alive_across_returns_and_balances_each_failure() {
    compare_sanitized_program("owned-views", "xx\n");
    check_record_storage("owned-remainder");
}

#[test]
fn field_storage_borrows_without_copying_or_allocating() {
    check_record_storage("field-storage");
}

fn check_record_storage(name: &str) {
    let path = format!("tests/programs/{name}.alu");
    let source = path.as_str();
    let exe = executable(name);
    sanitized_command(source, &exe);
    let reference = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(reference.status.success(), "{reference:?}");
    for (args, expected) in [
        ("8 0 0 0 2 2", "data\nlabel\n"),
        ("8 1 0 0 2 2", "\nlabel\n"),
        ("8 2 0 0 2 2", "data\n\n"),
        ("8 0 0 1 2 2", "label\n"),
        ("8 0 0 2 2 2", "data\n"),
    ] {
        let output = Command::new(&exe)
            .env("ALUNAN_TEST_FIRST_SIZE", "4")
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected.as_bytes());
        assert!(output.stderr.is_empty());
        if args == "8 0 0 0 2 2" {
            assert_eq!(output, reference);
        }
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn callback_bound_allows_ordinary_effects_through_result_helpers() {
    compare_sanitized_program("callback-result-forward", "done\n");
}

#[test]
fn receiver_fields_survive_layout_changes_and_forwarding_through_helpers() {
    compare_sanitized_program("receiver-trait", "");
    compare_sanitized_program("receiver-effect", "");
    compare_sanitized_program("receiver-fields", "log\nxx\nxx\n");
    let ir = Command::new(ALUNAN)
        .args(["dump-ir", "tests/programs/receiver-fields.alu"])
        .output()
        .unwrap();
    let dump = String::from_utf8(ir.stdout).unwrap();
    assert!(dump.contains("SearchState only { &count }"), "{dump}");
    assert!(dump.contains("SearchState.hits"), "{dump}");
}

#[test]
fn permission_aliases_retain_the_selected_range_of_the_original_array() {
    compare_sanitized_program("permission-aliases", "ax\n");
    compare_sanitized_program("permission-ranges", "a\nb\n");
    compare_sanitized_program("permission-effect", "z\n");
}

#[test]
fn mixed_field_borrows_update_the_original_through_calls_and_remainders() {
    compare_sanitized_program("mixed-fields", "aa\naa\naa\n");
    compare_sanitized_program("mixed-forward", "");
}

#[test]
fn mixed_field_borrows_use_the_original_slots_after_last_use_analysis() {
    compare_sanitized_program("held-fields", "ax\n");
}

#[test]
fn conditional_fields_execute_both_arms_without_a_dynamic_loan_test() {
    compare_sanitized_program("field-choice", "");
}

#[test]
fn method_exits_forward_through_a_mutable_receiver_to_exact_catches() {
    compare_statuses("method-exits", &[1, 2, 0, 0]);
}

#[test]
fn borrowed_patterns_keep_disjoint_fields_live_until_their_own_last_use() {
    compare_sanitized_program("borrow-pattern", "line\n");
}

#[test]
fn named_lifetimes_keep_the_matching_buffer_live_after_mutating_the_count() {
    compare_sanitized_program("named-lifetimes", "ax\n");
}

#[test]
fn stored_lifetimes_keep_the_input_alive_after_the_window_goes_out_of_scope() {
    compare_sanitized_program("window", "xx\n");
}

#[test]
fn callback_lifetimes_apply_to_fresh_inputs_on_each_call() {
    compare_sanitized_program("callback-lifetimes", "cb\naa\n");
}

#[test]
fn field_writes_preserve_the_other_field_when_one_request_fails() {
    check_record_storage("field-writes");
}

#[test]
fn field_growth_preserves_disjoint_views_and_frees_after_each_failure() {
    check_record_storage("field-growth");
}

#[test]
fn method_growth_uses_the_field_in_the_remaining_owner() {
    check_record_storage("method-growth");
}

#[test]
fn borrowed_pairs_inspect_disjoint_results_before_moving_the_pair() {
    compare_sanitized_program("borrow-pair", "abc\n");
    compare_sanitized_program("borrow-pair-wide", "");
}

#[test]
fn borrowed_remainders_keep_the_original_layout_and_release_each_owner() {
    compare_sanitized_program("borrow-rest", "line\n");
    check_record_storage("borrow-rest-owned");
}

#[test]
fn window_parameters_keep_the_result_source_through_callbacks_and_handlers() {
    compare_sanitized_program("window-parameter", "xx\n");
    compare_sanitized_program("window-operation", "aa\n");
}

#[test]
fn stored_allocator_keeps_the_caller_input_after_freeing_both_owners() {
    check_record_storage("stored-allocator");
}

#[test]
fn pattern_commands_match_run_bytes_diagnostics_and_status() {
    for name in ["line", "stream", "capture"] {
        let path = format!("examples/{name}.alu");
        let exe = executable(name);
        let build = Command::new(ALUNAN)
            .args(["build", &path, "-o"])
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let compare = |args: &[&str], data: &[u8]| {
            let reference = run(Command::new(ALUNAN).args(["run", &path]).args(args), data);
            let native = run(Command::new(&exe).args(args), data);
            assert_eq!(native, reference, "{name} {args:?} length {}", data.len());
        };
        for args in [&[][..], &["x", "y"], &[""], &["a\nb"]] {
            compare(args, b"");
        }
        for data in [
            &b""[..],
            b"quiet\n",
            b"\n\nark\0\xff\r\nark\nno",
            b"bark",
            b"ark\nark\n",
        ] {
            compare(&["ark"], data);
        }
        for size in [8191usize, 8192, 8193, 16391] {
            let mut data = vec![b'x'; size - 3];
            data.extend_from_slice(b"ark\n");
            compare(&["ark"], &data);
        }
        let directory = || fs::File::open(".").unwrap();
        let reference = Command::new(ALUNAN)
            .args(["run", &path, "ark"])
            .stdin(directory())
            .output()
            .unwrap();
        assert_eq!(reference.status.code(), Some(2));
        let native = Command::new(&exe)
            .arg("ark")
            .stdin(directory())
            .output()
            .unwrap();
        assert_eq!(native, reference);
        fs::remove_file(exe).unwrap();
    }
}

#[test]
fn pattern_commands_preserve_typed_errors_and_non_utf8_arguments() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let path = "tests/programs/pattern-errors.alu";
    let exe = executable("pattern-errors");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", path])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for (bytes, status) in (1..=11)
        .map(|size| vec![b'x'; size])
        .chain([b"abc\xff".to_vec(), b"x\xe0".to_vec()])
        .zip([3, 3, 4, 4, 5, 6, 7, 8, 9, 0, 1, 11, 10])
    {
        let pattern = OsStr::from_bytes(&bytes);
        let reference = Command::new(ALUNAN)
            .args(["run", path])
            .arg(pattern)
            .output()
            .unwrap();
        let native = Command::new(&exe).arg(pattern).output().unwrap();
        assert_eq!(native.status.code(), Some(status), "{bytes:?}");
        assert_eq!(native, reference, "{bytes:?}");
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn stream_reports_match_whole_input_at_every_split() {
    let input = b"ark\n\nxark\xff\nmiss\nbark";
    for name in ["stream", "line"] {
        let exe = executable(&format!("stream-split-{name}"));
        sanitized_command(&format!("examples/{name}.alu"), &exe);
        for split in 1..=input.len() {
            for fail in [false, true] {
                // A failed read leaves the last, unterminated line pending.
                let bytes = if fail {
                    let prefix = &input[..split];
                    &prefix[..prefix
                        .iter()
                        .rposition(|&b| b == b'\n')
                        .map_or(0, |i| i + 1)]
                } else {
                    input
                };
                let hits: Vec<_> = bytes
                    .split(|&b| b == b'\n')
                    .filter(|line| line.windows(3).any(|s| s == b"ark"))
                    .collect();
                let expected: Vec<_> = hits
                    .iter()
                    .flat_map(|line| line.iter().copied().chain(std::iter::once(b'\n')))
                    .collect();
                let result = run(
                    Command::new(&exe)
                        .env("ALUNAN_TEST_SPLIT", split.to_string())
                        .args(["8192", "0", if fail { "2" } else { "0" }, "0", "-"])
                        .arg(hits.len().to_string()),
                    input,
                );
                assert_eq!(
                    result.status.code(),
                    Some(if fail { 2 } else { 0 }),
                    "{name} {split} {result:?}"
                );
                assert_eq!(result.stdout, expected, "{name} {split} {fail}");
                assert_eq!(
                    result.stderr,
                    if fail {
                        b"read failed\n".as_slice()
                    } else {
                        b""
                    }
                );
            }
        }
        fs::remove_file(exe).unwrap();
    }
}

#[test]
fn pattern_commands_release_split_lines_on_failed_read_write_or_growth() {
    for name in ["stream", "line"] {
        let path = format!("examples/{name}.alu");
        let exe = executable(&format!("pattern-fail-{name}"));
        sanitized_command(&path, &exe);
        for (args, status, out, err) in [
            ("8 0 0 0 0 1", 0, "bark\n", ""),
            ("4 0 0 0 1 1", 0, "bark\n", ""),
            ("4 1 0 0 1 0", 2, "", "out of memory\n"),
            ("2 2 0 0 2 0", 2, "", "out of memory\n"),
            ("4 0 2 0 1 0", 2, "", "read failed\n"),
            ("4 0 0 1 1 1", 2, "", "write failed\n"),
        ] {
            let result = run(Command::new(&exe).args(args.split_whitespace()), b"bark\n");
            assert_eq!(
                result.status.code(),
                Some(status),
                "{name} {args} {result:?}"
            );
            assert_eq!(result.stdout, out.as_bytes());
            assert_eq!(result.stderr, err.as_bytes());
        }
        fs::remove_file(exe).unwrap();
    }
}

#[test]
fn pattern_commands_call_report_once_for_each_line_including_empty_lines() {
    let path = "tests/programs/bytes.alu";
    let exe = executable("pattern-report");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", path])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    for (input, calls) in [(&b""[..], 0), (b"\n", 1), (b"\n\n", 2), (b"a\r\n\n\xff", 3)] {
        let reference = run(Command::new(ALUNAN).args(["run", path, "x"]), input);
        let native = run(Command::new(&exe).arg("x"), input);
        assert_eq!(native.stdout, b"//\0\xff\n\"\\\n".repeat(calls));
        assert_eq!(native.status.code(), Some(if calls == 0 { 1 } else { 0 }));
        assert_eq!(native, reference);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn arena_releases_each_successful_request_before_reset_and_on_copy_failure() {
    for (name, sizes, releases, host_cases) in [
        (
            "arena",
            &[3, 6, 3, 5][..],
            2,
            &[("8 1 0 0 0 2", 0, "ark\ncafé\n")][..],
        ),
        (
            "arena-copy",
            &[5][..],
            1,
            &[("8 0 0 0 1 1", 0, "café\n"), ("8 1 0 0 1 0", 1, "")][..],
        ),
        (
            "arena-read",
            &[3, 3][..],
            2,
            &[("8 1 0 0 0 0", 0, ""), ("8 1 1 0 0 0", 1, "")][..],
        ),
        (
            "arena-handler",
            &[3, 7, 3, 7][..],
            4,
            &[("8 1 0 0 0 2", 0, "one two\none two\n")][..],
        ),
    ] {
        let path = format!("tests/programs/{name}.alu");
        let exe = executable(name);
        sanitized_arena(&path, sizes, releases, 1, &exe);
        let reference = Command::new(ALUNAN).args(["run", &path]).output().unwrap();
        for &(args, status, expected) in host_cases {
            let native = Command::new(&exe)
                .args(args.split_whitespace())
                .output()
                .unwrap();
            assert_eq!(
                native.status.code(),
                Some(status),
                "{name} {args} {native:?}"
            );
            assert_eq!(native.stdout, expected.as_bytes());
            assert!(native.stderr.is_empty());
            if status == 0 {
                assert_eq!(native, reference);
            }
        }
        fs::remove_file(exe).unwrap();
    }
}

#[test]
fn effect_sets_charge_the_expanded_permissions_through_handlers_and_callbacks() {
    check_effect_allocations("effect-sets", "found\n");
}

#[test]
fn effect_transfer_releases_the_destination_after_a_write_failure() {
    check_effect_allocations("effect-transfer", "café\n");
}

fn check_effect_allocations(name: &str, success: &str) {
    let path = format!("tests/programs/{name}.alu");
    let source = path.as_str();
    let exe = executable(name);
    sanitized_command(source, &exe);
    let reference = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    for (args, status, expected) in [
        ("8 0 0 0 1 1", 0, success),
        ("8 1 0 0 1 0", 1, ""),
        ("8 0 0 1 1 1", 0, ""),
    ] {
        let native = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stdout, expected.as_bytes());
        assert!(native.stderr.is_empty());
        if args == "8 0 0 0 1 1" {
            assert_eq!(native, reference);
        }
    }
    fs::remove_file(exe).unwrap();
}

fn counted_matcher(src: &std::path::Path, name: &str) -> String {
    let dump = Command::new(ALUNAN)
        .arg("dump-c")
        .arg(src)
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = String::from_utf8(dump.stdout).unwrap();
    let (before, matcher) = c.split_once(&format!("// {name} at line")).unwrap();
    format!(
        "#include <stdio.h>\n{before}// {name} at line{}",
        matcher.replacen('{', "{ fputc('M', stderr);", 1)
    )
}

fn count_matcher_calls(src: &std::path::Path, exe: &std::path::Path, name: &str) {
    sanitize(counted_matcher(src, name).as_bytes(), exe);
}

#[test]
fn policy_constants_share_checks_without_sharing_handlers() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("topic.alu");
    let exe = dir.path().join("topic");
    let source = include_str!("programs/policy-constants.alu");
    for (program, same) in [
        (source.to_owned(), true),
        (
            source.replace(
                "b\"audit\";\n    const prefix: Bytes = b\"app/\"",
                "b\"audit\";\n    const prefix: Bytes = b\"audit/\"",
            ),
            false,
        ),
    ] {
        fs::write(&src, program).unwrap();
        count_matcher_calls(&src, &exe, "startsWith");
        for arg in ["", "app", "app/", "app/hits", "audit/hits"] {
            let reference = Command::new(ALUNAN)
                .arg("run")
                .arg(&src)
                .arg(arg)
                .output()
                .unwrap();
            let native = Command::new(&exe).arg(arg).output().unwrap();
            let mut expected = String::new();
            let mut calls = 0;
            for topic in ["app/hits", arg] {
                calls += 1;
                if topic.starts_with("app/") {
                    expected += &format!("metrics\n{topic}\n");
                    if same {
                        expected += &format!("audit\n{topic}\n");
                    } else {
                        calls += 1;
                    }
                }
            }
            assert!(reference.status.success(), "{reference:?}");
            assert_eq!(native.status, reference.status);
            assert!(reference.stderr.is_empty());
            assert_eq!(reference.stdout, expected.as_bytes());
            assert_eq!(native.stdout, reference.stdout);
            assert_eq!(native.stderr, vec![b'M'; calls], "{arg} same={same}");
        }
    }
}

#[test]
fn policy_generic_forwards_constants_and_catches_empty_prefix_errors() {
    compare_sanitized_program("policy-generic", "app/hits\naudit/hits\n");
    compare_sanitized_program("policy-generic-raise", "");
}

#[test]
fn policy_effect_uses_each_handler_for_its_own_policy_despite_identical_bytes() {
    compare_sanitized_program("policy-effect", "metrics\napp/hits\naudit\napp/hits\n");
}

#[test]
fn policy_refinement_checks_only_dynamic_inputs_and_reuses_equal_prefixes() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("topic.alu");
    let exe = dir.path().join("topic");
    let source = include_str!("programs/policy-refinement.alu");
    for same in [true, false] {
        let changed = source.replace(
            "b\"audit\";\n    const prefix: Bytes = b\"app/\"",
            "b\"audit\";\n    const prefix: Bytes = b\"audit/\"",
        );
        fs::write(&src, if same { source } else { &changed }).unwrap();
        count_matcher_calls(&src, &exe, "startsWith");
        for arg in ["app", "app/", "audit/hits", "app/test"] {
            let reference = Command::new(ALUNAN)
                .arg("run")
                .arg(&src)
                .arg(arg)
                .output()
                .unwrap();
            let native = Command::new(&exe).arg(arg).output().unwrap();
            let mut out = String::from("metrics\napp/hits\n");
            if same {
                out += "audit\napp/hits\n";
            }
            // One explicit guard in relay and the first guard in both.
            let mut calls = 2;
            if arg.starts_with("app/") {
                out += &format!("metrics\n{arg}\n");
                if same {
                    out += &format!("audit\n{arg}\n");
                } else {
                    calls += 1;
                }
            }
            assert!(reference.status.success(), "{reference:?}");
            assert!(reference.stderr.is_empty());
            assert_eq!(native.status, reference.status);
            assert_eq!(reference.stdout, out.as_bytes());
            assert_eq!(native.stdout, reference.stdout);
            assert_eq!(native.stderr, vec![b'M'; calls], "{arg} same={same}");
        }
    }
}

#[test]
fn policy_operation_checks_the_input_once_for_two_requests() {
    let src = "tests/programs/policy-operation.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("topic");
    count_matcher_calls(src.as_ref(), &exe, "allowed<Metrics>");
    for args in [&[][..], &[""], &["audit"], &["m"], &["mark"]] {
        let reference = Command::new(ALUNAN)
            .args(["run", src])
            .args(args)
            .output()
            .unwrap();
        let native = Command::new(&exe).args(args).output().unwrap();
        assert!(reference.status.success(), "{reference:?}");
        let mut out = String::from("metrics\n");
        if let [arg] = args
            && arg.starts_with('m')
        {
            out += &format!("{arg}\n{arg}\n");
        }
        assert_eq!(native.status, reference.status);
        assert!(reference.stderr.is_empty());
        assert_eq!(reference.stdout, out.as_bytes());
        assert_eq!(native.stdout, reference.stdout);
        assert_eq!(native.stderr, vec![b'M'; args.len()]);
    }
}

#[test]
fn scoped_paths_match_unix_bytes_with_no_runtime_literal_check() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let src = "tests/programs/scoped-paths.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("paths");
    count_matcher_calls(src.as_ref(), &exe, "matchGlob");
    let literal = Command::new(&exe).output().unwrap();
    assert!(literal.status.success());
    assert_eq!(literal.stdout, b"api/hits.log\n");
    assert!(literal.stderr.is_empty());
    let cases: &[(&[u8], usize)] = &[
        (b"api/today.log", 1),
        (b"today.log", 0),
        (b"api/old/today.log", 0),
        (b"api/config.toml", 0),
        (b"../today.log", 0),
        (b"/api/today.log", 0),
        (b"api/.hidden.log", 0),
        (b"api/.log", 0),
        (b"api/log.LOG", 0),
        (b"security/x.log", 2),
        (b"security/\xff.log", 2),
        (b"\xff/x.log", 1),
    ];
    for &(raw, n) in cases {
        let arg = OsStr::from_bytes(raw);
        let reference = Command::new(ALUNAN)
            .args(["run", src])
            .arg(arg)
            .output()
            .unwrap();
        let native = Command::new(&exe).arg(arg).output().unwrap();
        assert_eq!(reference.status.code(), Some(i32::from(n == 0)), "{raw:?}");
        assert!(reference.stderr.is_empty());
        assert_eq!(reference.stdout, [raw, b"\n"].concat().repeat(n));
        assert_eq!(native.stdout, reference.stdout);
        assert_eq!(native.status, reference.status);
        assert_eq!(native.stderr, vec![b'M'; 1 + usize::from(n > 0)]);
    }
}

#[test]
fn failed_close_preserves_the_replacement_and_reports_both_errors() {
    let src = "tests/programs/failed-close.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("close");
    sanitized_command(src, &exe);
    let reference = Command::new(ALUNAN).args(["run", src]).output().unwrap();
    assert!(reference.status.success(), "{reference:?}");
    for (args, status) in [("8 0 0 0 2 0", 0), ("8 1 0 0 1 0", 3), ("8 2 0 0 2 0", 4)] {
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_FIRST_SIZE", "4")
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stderr, reference.stderr);
        assert_eq!(native.stdout, reference.stdout);
    }
}

#[test]
fn acquisition_keeps_the_header_alive_and_closes_every_successful_file() {
    let source = "tests/programs/acquire.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("acquire");
    sanitized_command(source, &exe);
    let reference = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(reference.status.success(), "{reference:?}");
    for (args, status, expected) in [
        ("8 0 0 0 2 1", 0, "data\n"),
        ("8 1 0 0 1 0", 1, ""),
        ("8 0 0 1 1 1", 2, ""),
        ("8 2 0 0 2 1", 3, "data\n"),
    ] {
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_FIRST_SIZE", "4")
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stdout, expected.as_bytes());
        assert!(native.stderr.is_empty());
        if status == 0 {
            assert_eq!(native, reference);
        }
    }
}

#[test]
fn pending_close_preserves_the_reason_and_releases_the_returned_owner_once() {
    let source = include_str!("programs/pending-close.alu");
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("retry");
    let file = dir.path().join("retry.alu");
    for (locked, expected) in [(false, 0), (true, 3)] {
        fs::write(
            &file,
            source.replace("alloc, false", &format!("alloc, {locked}")),
        )
        .unwrap();
        sanitized_command(file.to_str().unwrap(), &exe);
        for (args, status) in [
            ("8 0 0 0 1 0", 0),
            ("8 0 0 0 1 0 none", expected),
            ("8 1 0 0 1 0 none", 1),
        ] {
            let native = Command::new(&exe)
                .env("ALUNAN_TEST_FIRST_SIZE", "4")
                .args(args.split_whitespace())
                .output()
                .unwrap();
            assert_eq!(native.status.code(), Some(status), "{native:?}");
            assert!(native.stdout.is_empty() && native.stderr.is_empty());
            if status != 1 {
                let mut reference = Command::new(ALUNAN);
                reference.arg("run").arg(&file);
                if !args.ends_with("none") {
                    reference.arg("close");
                }
                assert_eq!(native, reference.output().unwrap());
            }
        }
    }
}

#[test]
fn deferred_owner_cleans_up_on_growth_and_output_failures() {
    check_deferred_cleanup(
        "tests/programs/deferred-owner.alu",
        "4",
        &[
            ("8 0 0 0 4 2", 0, "label\ndata!\n"),
            ("8 1 0 0 1 0", 1, ""),
            ("8 2 0 0 2 0", 1, ""),
            ("8 3 0 0 3 0", 1, ""),
            ("8 4 0 0 4 0", 1, ""),
            ("8 0 0 1 4 1", 2, ""),
            ("8 0 0 2 4 2", 2, "label\n"),
        ],
    );
}

#[test]
fn storage_swap_preserves_cleanup_on_all_six_failure_paths() {
    check_deferred_cleanup(
        "tests/programs/storage-swap.alu",
        "3",
        &[
            ("8 0 0 0 3 3", 0, "second\none\ncafé\n"),
            ("8 1 0 0 1 0", 1, ""),
            ("8 2 0 0 2 0", 1, ""),
            ("8 3 0 0 3 2", 1, "second\none\n"),
            ("8 0 0 1 2 1", 2, ""),
            ("8 0 0 2 2 2", 2, "second\n"),
            ("8 0 0 3 3 3", 2, "second\none\n"),
        ],
    );
}

fn check_deferred_cleanup(source: &str, first: &str, cases: &[(&str, i32, &str)]) {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("defer");
    sanitized_command(source, &exe);
    let reference = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    for &(args, status, output) in cases {
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_FIRST_SIZE", first)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stdout, output.as_bytes());
        assert!(native.stderr.is_empty());
        if status == 0 {
            assert_eq!(native, reference);
        }
    }
}

#[test]
fn scalar_union_distinguishes_equal_payloads_and_preserves_full_widths() {
    let source = include_str!("programs/scalar-union.alu");
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("union");
    let file = dir.path().join("union.alu");
    for (count, signed) in [(1usize, 1isize), (usize::MAX, isize::MAX)] {
        let src = source
            .replace("Count = 1;", &format!("Count = {count};"))
            .replace("n == 1", &format!("n == {count}"))
            .replace("Int = 1;", &format!("Int = {signed};"))
            .replace(
                "classify(signed) != 1",
                &format!("classify(signed) != {signed}"),
            );
        fs::write(&file, src).unwrap();
        let dump = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&file)
            .output()
            .unwrap();
        assert!(dump.status.success(), "{dump:?}");
        let mut code = dump.stdout;
        code.extend_from_slice(b"\n_Static_assert(sizeof(ByteUnion) == 2, \"byte union\");\n_Static_assert(sizeof(ScalarUnion) == 16, \"word union\");\n");
        sanitize(&code, &exe);
        for args in [&[][..], &["enabled"][..]] {
            let expected = Command::new(ALUNAN)
                .arg("run")
                .arg(&file)
                .args(args)
                .output()
                .unwrap();
            assert!(expected.status.success(), "{expected:?}");
            let native = Command::new(&exe).args(args).output().unwrap();
            assert_eq!(native, expected);
        }
    }
}

#[test]
fn loop_progress_preserves_escapes_and_trailing_spaces_without_runtime_measurements() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let src = "tests/programs/loop-progress.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("loop");
    let dump = Command::new(ALUNAN).args(["dump-c", src]).output().unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    let inputs: &[(&[u8], &[u8])] = &[
        (b"", b"\n"),
        (b"   ", b"\n"),
        (b":", b"\n"),
        (b"a\\:b:second  ", b"a\\:b\n"),
        (b"\\\\:x", b"\\\\\n"),
        (b"abc\\", b"abc\\\n"),
        (b"\xff\\:abc  ", b"\xff\\:abc\n"),
    ];
    for &(line, output) in inputs {
        let arg = OsStr::from_bytes(line);
        let reference = Command::new(ALUNAN)
            .args(["run", src])
            .arg(arg)
            .output()
            .unwrap();
        assert!(reference.status.success(), "{reference:?}");
        assert_eq!(reference.stdout, output);
        let actual = Command::new(&exe).arg(arg).output().unwrap();
        assert_eq!(reference, actual);
    }
}

#[test]
fn window_value_retains_the_original_storage_with_or_without_scratch() {
    compare_sanitized_program("window-value", "xx\n");
    let source = "tests/programs/window-consume.alu";
    let exe = executable("window-consume");
    sanitized_command(source, &exe);
    let reference = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert_eq!(reference.stdout, b"aaa\n");
    assert!(reference.status.success() && reference.stderr.is_empty());
    for args in ["8 0 0 0 1 1", "8 1 0 0 1 1"] {
        let native = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native, reference);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn callback_owner_returns_storage_by_value_and_closes_it_once() {
    check_deferred_cleanup(
        "tests/programs/callback-owner.alu",
        "5",
        &[
            ("8 0 0 0 1 1", 0, "café\n"),
            ("8 1 0 0 1 0", 1, ""),
            ("8 0 0 1 1 1", 2, ""),
        ],
    );
}

fn check_guarded_output(name: &str, branches: usize, lines: &[&str]) {
    let source = format!("tests/programs/{name}.alu");
    let exe = executable(name);
    let dump = Command::new(ALUNAN)
        .args(["dump-c", &source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let code = std::str::from_utf8(&dump.stdout).unwrap();
    assert_eq!(code.matches("; else goto ").count(), branches);
    sanitize(&dump.stdout, &exe);
    for (n, expected) in lines.iter().enumerate() {
        let args = vec!["x"; n];
        let reference = Command::new(ALUNAN)
            .args(["run", &source])
            .args(&args)
            .output()
            .unwrap();
        assert!(reference.status.success(), "{reference:?}");
        assert_eq!(reference.stdout, format!("{expected}\n").as_bytes());
        assert_eq!(Command::new(&exe).args(args).output().unwrap(), reference);
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn else_if_evaluates_only_reached_tests_once_in_source_order() {
    check_guarded_output(
        "else-if",
        11,
        &[
            "A\nfirst\nempty\none",
            "A\nB\nsecond\nx\ntwo",
            "A\nB\nC\nthird\nx\nthree",
            "A\nB\nC\nlast\nx\nother",
        ],
    );
}

#[test]
fn handler_slices_write_only_inside_the_installed_views() {
    // Two nonempty checks and the source guard on mid.
    check_guarded_output(
        "handler-slices",
        3,
        &[".LR...", ".L.R..", ".L..R.", ".L....", "......"],
    );
}

#[test]
fn byte_choice_uses_source_guards_and_updates_the_selected_byte() {
    check_guarded_output("byte-choice", 5, &[".ZXX", ".XYX"]);
}

#[test]
fn guarded_snapshot_emits_only_the_three_source_conditions() {
    check_guarded_output("guarded-snapshot", 3, &["L", "R", "R"]);
}

#[test]
fn scoped_io_keeps_the_host_file_open_and_denies_an_unbound_append() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let source = "tests/programs/append-handle.alu";
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("append");
    let path = tmp.path().join("today.log");
    let raw = OsStr::from_bytes(b"\xffhit");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = std::str::from_utf8(&dump.stdout).unwrap();
    assert!(!c.contains("*/*.log"));
    assert!(!c.contains("open("));
    sanitize(&dump.stdout, &exe);
    let denied = Command::new(ALUNAN)
        .args(["run", source])
        .arg(raw)
        .output()
        .unwrap();
    assert_eq!(denied.status.code(), Some(2));
    assert!(denied.stdout.is_empty() && denied.stderr.is_empty());
    assert_eq!(Command::new(&exe).arg(raw).output().unwrap(), denied);
    let host = format!(
        "#define ALUNAN_EMBEDDED\n{c}\n{}",
        include_str!("append_host.c")
    );
    sanitize(host.as_bytes(), &exe);
    for (fail, status, expected) in [
        ("0", 0, b"old\xffhit\x00\xff!".as_slice()),
        ("1", 2, b"old!"),
        ("2", 2, b"old\xffhit!"),
    ] {
        fs::write(&path, b"old").unwrap();
        let out = Command::new(&exe)
            .arg(&path)
            .arg(fail)
            .arg(raw)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
        assert_eq!(fs::read(&path).unwrap(), expected);
    }
}

fn check_append_writers(source: &str, branches: usize, cases: &[(&str, i32, &str, &str)]) {
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("writers");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = std::str::from_utf8(&dump.stdout).unwrap();
    assert!(!c.contains("*/*.log"));
    assert_eq!(c.matches("; else goto ").count(), branches);
    let host = r#"
static Result append_bytes(void *context, Bytes bytes) {
    int fd = *(int *)context;
    if (fd < 0) return (Result){.error=WRITE_ERROR, .value=ENOSPC};
    int error = write_all(fd, bytes.data, bytes.len);
    return (Result){.error=error ? WRITE_ERROR : OK, .value=error};
}
int main(int argc, char **argv) {
    if (argc != 3) return 90;
    int fail = atoi(argv[2]);
    int first = fail == 1 ? -1 : STDOUT_FILENO;
    int second = fail == 2 ? -1 : STDERR_FILENO;
    return alunan_command(2, argv, (Writer){&first, append_bytes}, (Writer){&second, append_bytes});
}
"#;
    sanitize(
        format!("#define ALUNAN_EMBEDDED\n{c}\n{host}").as_bytes(),
        &exe,
    );
    for &(fail, status, first, second) in cases {
        let out = Command::new(&exe).args(["data", fail]).output().unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert_eq!(out.stdout, first.as_bytes());
        assert_eq!(out.stderr, second.as_bytes());
    }
}

#[test]
fn generic_scopes_dispatch_to_the_two_requested_handles_without_runtime_policy_checks() {
    check_append_writers(
        "tests/programs/append-scopes.alu",
        2,
        &[
            ("0", 0, "data", "saved"),
            ("1", 2, "", ""),
            ("2", 2, "data", ""),
        ],
    );
}

#[test]
fn callback_files_bind_only_the_requested_writer() {
    check_append_writers(
        "tests/programs/callback-files.alu",
        1,
        &[
            ("0", 0, "event", ""),
            ("1", 2, "", ""),
            ("2", 0, "event", ""),
        ],
    );
}

#[test]
fn scoped_io_open_preserves_prefix_and_closes_once_even_after_write_and_close_fail() {
    let raw = include_str!("programs/open-append.alu");
    let handled = include_str!("programs/open-handler.alu");
    let direct = handled.replace(
        "save(&mut file, argv[2])",
        "handle Output.write(argv[2]) with LogOutput(&mut file)",
    );
    let mixed = raw
        .replace(
            "let mut file =",
            r#"let path = if data.len() > 0 { name } else { b"api/today.log" }; let mut file ="#,
        )
        .replace("openAppend(name)", "openAppend(path)");
    let literal = handled.replace(
        r#"let opened = dir.openAppend(b"api/today.log");"#,
        r#"let name = b"api/today.log"; let opened = dir.openAppend(name);"#,
    );
    for (program, dynamic) in [
        (raw, true),
        (&mixed, true),
        (handled, false),
        (&literal, false),
        (&direct, false),
    ] {
        check_directory(program, dynamic);
    }
}

#[test]
fn generic_directory_preserves_pattern_and_close_outcomes_through_callbacks() {
    for source in [
        include_str!("programs/open-generic.alu"),
        include_str!("programs/open-callback.alu"),
        include_str!("programs/grant-callback.alu"),
    ] {
        check_directory(source, true);
        check_directory(
            &source.replace("openAppend(name)", r#"openAppend(b"api/today.log")"#),
            false,
        );
    }
}

fn check_directory(program: &str, dynamic: bool) {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("test.alu");
    let exe = tmp.path().join("test");
    let path = tmp.path().join("existing.log");
    fs::write(&src, program).unwrap();
    let dump = Command::new(ALUNAN)
        .arg("dump-c")
        .arg(&src)
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = String::from_utf8(dump.stdout).unwrap();
    assert_eq!(c.matches(" = path_matches(").count(), usize::from(dynamic));
    let body = format!(
        "#define ALUNAN_EMBEDDED\n{c}\n{}",
        include_str!("directory_host.c")
    );
    sanitize(body.as_bytes(), &exe);
    let run = |name: &str, fail: i32, status: i32, calls: &[u8]| {
        fs::write(&path, b"old").unwrap();
        let out = Command::new(&exe)
            .arg(&path)
            .arg(fail.to_string())
            .arg(name)
            .arg(OsStr::from_bytes(b"\xffhit"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert_eq!(out.stdout, calls);
        assert!(out.stderr.is_empty(), "{out:?}");
        let expected: &[u8] = if matches!(status, 0 | 3) {
            b"old\xffhit"
        } else {
            b"old"
        };
        assert_eq!(fs::read(&path).unwrap(), expected);
    };
    for status in 0..=4 {
        run(
            "api/today.log",
            status,
            status,
            if status == 1 { b"o" } else { b"owc" },
        );
    }
    if dynamic {
        for name in [
            "today.log",
            "../today.log",
            "api/old/today.log",
            "api/.today.log",
            "api/today.LOG",
            "api/config.toml",
            "api/.log",
            "/today.log",
            "",
        ] {
            run(name, 0, 1, b"");
        }
        run("api/missing.log", 0, 1, b"o");
        run("other/today.log", 0, 1, b"o");
    }
}

#[path = "support/grants.rs"]
mod grants;

#[test]
fn ownership_model_native_grant_identity_preserves_operations_and_erases_the_binding() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("test.alu");
    let exe = tmp.path().join("test");
    let dump = |source: &str| {
        fs::write(&src, source).unwrap();
        let out = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&src)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    for grants::Case { source, outcomes } in grants::cases() {
        let c = dump(source);
        let dynamic = source == include_str!("programs/grant-pair.alu");
        assert_eq!(c.matches(" = path_matches(").count(), usize::from(dynamic));
        if source == include_str!("programs/grant-loop.alu") {
            let plain = source
                .replace(", G>", ">")
                .replace("    with grant(logs) as dir<A> {", "")
                .replace("dir.openAppend", "logs.openAppend")
                .replace("\n    }\n}", "\n\n}");
            let code = |s: &str| {
                s.lines()
                    .map(|l| l.split("//").next().unwrap())
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            assert_eq!(code(&dump(&plain)), code(&c));
        }
        let mode = if source == grants::RECORD_GRANTS {
            "#define TWO_DIRECTORIES"
        } else {
            ""
        };
        let host = format!(
            "#define ALUNAN_EMBEDDED\n{mode}\n{c}\n{}",
            include_str!("grant_host.c")
        );
        sanitize(host.as_bytes(), &exe);
        for (fail, status, trace) in outcomes {
            let out = Command::new(&exe).arg(&fail).output().unwrap();
            assert_eq!(out.status.code(), Some(status.into()), "{out:?}");
            assert_eq!(out.stdout, trace.as_bytes());
            assert!(out.stderr.is_empty(), "{out:?}");
        }
    }
}

#[path = "support/paths.rs"]
mod paths;

#[test]
fn checked_open_counts_matchers_and_checks_each_host_decision() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("paths.alu");
    let mut binaries = std::collections::HashMap::new();
    for case in paths::cases() {
        let exe = tmp.path().join(format!("paths{}", binaries.len()));
        let binary = binaries.entry(case.source).or_insert_with_key(|source| {
            fs::write(&src, source).unwrap();
            let dump = Command::new(ALUNAN)
                .arg("dump-c")
                .arg(&src)
                .output()
                .unwrap();
            assert!(dump.status.success(), "{dump:?}");
            let c = String::from_utf8(dump.stdout).unwrap();
            let matcher = "static int path_matches(Bytes rule, Bytes path) {";
            if case.checks == 0 {
                assert!(!c.contains("path_matches"));
            }
            let counted = c.replace(matcher, &format!("{matcher} fputc('M', stderr);"));
            let host = format!(
                "#define ALUNAN_EMBEDDED\n#include <stdio.h>\n{counted}\n{}",
                include_str!("path_host.c")
            );
            sanitize(host.as_bytes(), &exe);
            exe
        });
        let result = Command::new(binary)
            .arg(case.path)
            .arg(case.fail.to_string())
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(case.status.into()), "{result:?}");
        assert_eq!(result.stdout, case.trace.as_bytes());
        assert_eq!(result.stderr, vec![b'M'; case.checks]);
    }
}

#[path = "support/assembled.rs"]
mod assembled;

#[test]
fn assembled_path_counts_component_and_completed_name_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("assembled.alu");
    fs::write(&src, assembled::SOURCE).unwrap();
    let dump = Command::new(ALUNAN)
        .arg("dump-c")
        .arg(&src)
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let matcher = "static int path_matches(Bytes rule, Bytes path) {";
    let c = String::from_utf8(dump.stdout).unwrap().replace(
        matcher,
        &format!("{matcher} fputc(rule.len == 1 && rule.data[0] == '*' ? 'C' : 'P', stderr);"),
    );
    let host = format!(
        "#define ALUNAN_EMBEDDED\n#include <stdio.h>\n{c}\n{}",
        include_str!("directory_host.c")
    );
    let exe = tmp.path().join("assembled");
    sanitize(host.as_bytes(), &exe);
    let path = tmp.path().join("today.log");
    fs::write(&path, b"existing").unwrap();
    for &(folder, stem, scans, status, trace) in assembled::CASES {
        let result = Command::new(&exe)
            .arg(&path)
            .args(["0", folder, stem])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(status.into()), "{result:?}");
        assert_eq!(result.stdout, trace.as_bytes());
        assert_eq!(result.stderr, vec![b'C'; scans]);
    }
    assert_eq!(fs::read(path).unwrap(), b"existing");
}

#[test]
fn checked_offsets_emit_only_the_source_guard_for_a_proved_read() {
    let source = "tests/programs/guarded-byte.alu";
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("guard");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = String::from_utf8(dump.stdout).unwrap();
    let (_, body) = c.split_once("// byteOrZero at line").unwrap();
    let (body, _) = body.split_once("\n}").unwrap();
    assert_eq!(body.matches("if (").count(), 1, "{body}");
    assert_eq!(body.matches(" < ").count(), 1, "{body}");
    assert_eq!(body.matches(".data[").count(), 1, "{body}");
    assert!(!body.contains('?') && !body.contains("abort("), "{body}");
    sanitize(c.as_bytes(), &exe);
    for (input, offset, status) in [
        ("", "", 1),
        ("k", "", 0),
        ("ark", "xx", 0),
        ("ark", "xxx", 1),
        ("ark", "xxxx", 1),
        ("ark", "x", 3),
    ] {
        let reference = Command::new(ALUNAN)
            .args(["run", source, input, offset])
            .output()
            .unwrap();
        assert_eq!(reference.status.code(), Some(status), "{reference:?}");
        assert_eq!(
            Command::new(&exe).args([input, offset]).output().unwrap(),
            reference
        );
    }
}

#[path = "support/handoff.rs"]
mod handoff;

#[test]
fn handoff_native_file_closes_match_the_interpreter_on_abort_and_denial() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("test.alu");
    let exe = tmp.path().join("test");
    let path = tmp.path().join("existing.log");
    fs::write(&src, handoff::SOURCE).unwrap();
    fs::write(&path, b"old").unwrap();
    let dump = Command::new(ALUNAN)
        .arg("dump-c")
        .arg(&src)
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let harness = format!(
        "#define ALUNAN_EMBEDDED\n{}\n{}",
        String::from_utf8(dump.stdout).unwrap(),
        include_str!("directory_host.c")
    );
    sanitize(harness.as_bytes(), &exe);
    for (count, fail, calls) in handoff::CASES {
        let out = Command::new(&exe)
            .arg(&path)
            .arg(fail.to_string())
            .args(std::iter::repeat_n("arg", count - 1))
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(if fail == 1 { 1 } else { 134 }),
            "{out:?}"
        );
        assert_eq!(out.stdout, calls.as_bytes(), "{count} {fail}");
        assert!(out.stderr.is_empty(), "{out:?}");
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }
}

#[test]
fn info_exits_dispatch_equal_codes_and_retag_bound_values_on_both_engines() {
    compare_statuses("info-exits", &[1, 2, 0]);
    compare_statuses("info-redirect", &[1, 2, 0]);
    compare_statuses("info-wrapped", &[0]);
    for (name, tests) in [("info-exits", 1), ("info-redirect", 2), ("panic-mixed", 0)] {
        let dump = Command::new(ALUNAN)
            .args(["dump-c", &format!("tests/programs/{name}.alu")])
            .output()
            .unwrap();
        assert!(dump.status.success(), "{dump:?}");
        let c = String::from_utf8(dump.stdout).unwrap();
        assert_eq!(
            c.matches(".error == PANIC_INFO &&").count(),
            tests,
            "{name}"
        );
    }
}

#[test]
fn handler_sibling_writes_preserve_the_outer_bytes_without_a_runtime_overlap_test() {
    check_guarded_output(
        "handler-sibling",
        3,
        &[".LR...", ".L.R..", ".L..R.", ".L....", "......"],
    );
}

#[test]
fn copy_argument_preserves_the_original_count_and_borrowed_text() {
    compare_sanitized_program("copy-argument", "aa\naa\nba\n");
}

#[test]
fn nested_struct_moves_retain_the_label_and_positive_count_through_two_splits() {
    compare_sanitized_program("nested-struct", "aa\naa\nba\n");
}

#[test]
fn nested_owner_survives_either_failed_allocation_or_write() {
    check_record_storage("nested-owner");
}

#[test]
fn fixed_width_preserves_maxima_through_copies_results_unions_and_recursion() {
    compare_sanitized_program("fixed-width", "");
}

#[test]
fn fixed_add_matches_rust_for_every_pair_of_boundary_values() {
    use std::fmt::Write;
    compare_sanitized_program("fixed-add", "");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("pairs.alu");
    let mut source = String::new();
    let mut calls = String::new();
    for (width, max) in [(32, u64::from(u32::MAX)), (64, u64::MAX)] {
        writeln!(
            source,
            "fn test{width}(a: u{width}, b: u{width}, low: u{width}, overflow: Bool) -> Bool {{
            if wrappingAdd(a, b) != low {{ return false; }}
            match checkedAdd(a, b) {{
                Ok(n) => !overflow && n == low,
                Err(_) => overflow,
            }}
        }}"
        )
        .unwrap();
        let inputs = [0, 1, 2, max / 2, max / 2 + 1, max - 1, max];
        for a in inputs {
            for b in inputs {
                let (low, overflow) = if width == 32 {
                    let (low, overflow) = (a as u32).overflowing_add(b as u32);
                    (u64::from(low), overflow)
                } else {
                    a.overflowing_add(b)
                };
                writeln!(
                    calls,
                    "if !test{width}({a}, {b}, {low}, {overflow}) {{ return {width}; }}"
                )
                .unwrap();
            }
        }
    }
    writeln!(source, "fn main(args: &[Bytes]) -> Int {{ {calls} 0 }}").unwrap();
    fs::write(&file, source).unwrap();
    let reference = Command::new(ALUNAN).arg("run").arg(&file).output().unwrap();
    assert!(reference.status.success(), "{reference:?}");
    let dump = Command::new(ALUNAN)
        .arg("dump-c")
        .arg(&file)
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let native = dir.path().join("pairs");
    sanitize(&dump.stdout, &native);
    assert_eq!(Command::new(native).output().unwrap(), reference);
}

#[test]
fn float_union_preserves_precision_and_recovered_results() {
    compare_sanitized_program("float-union", "");
}

#[test]
fn scalar_union_width_preserves_tags_and_the_high_bit_when_widening() {
    let source = "tests/programs/union-width.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("width");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let mut code = dump.stdout;
    code.extend_from_slice(
        br#"
_Static_assert(sizeof(R0) == 8, "one Small field in Entry");
"#,
    );
    sanitize(&code, &exe);
    let interpreted = run(Command::new(ALUNAN).args(["run", source]), b"");
    assert!(interpreted.status.success(), "{interpreted:?}");
    assert_eq!(run(&mut Command::new(&exe), b""), interpreted);
}

#[test]
fn subtract_assign_checks_a_reverse_scan_and_updates_captures_and_fields() {
    compare_sanitized_program("subtract-assign", "");
}

#[test]
fn scalar_error_preserves_offset_and_skips_failed_lines() {
    compare_sanitized_program("parse-offset", "111\n");
    compare_sanitized_program("scalar-error", "");
}

#[test]
fn union_result_preserves_members_through_map_err_and_question_mark() {
    compare_sanitized_program("union-result", "");
}

#[test]
fn union_result_nested_preserves_borrowed_pairs_and_each_catch() {
    compare_sanitized_program("union-result-nested", "");
}

#[test]
fn finish_union_recovers_the_original_member_and_cleanup_error() {
    compare_sanitized_program("finish-union", "");
}

#[test]
fn error_group_keeps_both_utf8_tags_and_each_enum_payload() {
    compare_sanitized_program("error-group", "");
}

#[test]
fn finish_error_unions_preserve_both_causes_and_payloads_in_order() {
    compare_sanitized_program("finish-error-unions", "");
}

#[test]
fn selected_field_keeps_one_address_through_each_source_choice() {
    check_guarded_output("selected-field", 4, &["ZXX", "XYX"]);
    compare_sanitized_program("selected-field-method", "");
    compare_sanitized_program("selected-field-bound", "");
    compare_statuses("selected-field-refined", &[0, 0]);
}

#[test]
fn mutual_tail_transfers_swap_arguments_on_a_small_stack_even_without_optimization() {
    let source = "tests/programs/mutual-tail.alu";
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("mutual");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let build = run(
        Command::new("xcrun")
            .args(["clang", "-O0", "-std=c11", "-Werror", "-xc", "-", "-o"])
            .arg(&exe),
        &dump.stdout,
    );
    assert!(build.status.success(), "{build:?}");
    let small_stack = |command: &str, args: &[&str]| {
        Command::new("sh")
            .args(["-c", "ulimit -s 1024 && exec \"$@\"", "sh", command])
            .args(args)
            .output()
            .unwrap()
    };
    let reference = small_stack(ALUNAN, &["run", source]);
    assert!(reference.status.success(), "{reference:?}");
    assert_eq!(reference, small_stack(exe.to_str().unwrap(), &[]));
    sanitize(&dump.stdout, &exe);
    let other = small_stack(ALUNAN, &["run", source, "x"]);
    assert_eq!(other.status.code(), Some(1), "{other:?}");
    assert_eq!(other, Command::new(&exe).arg("x").output().unwrap());
}

#[test]
fn mutual_tail_transfers_release_array_storage_before_switching_frames() {
    compare_statuses("mutual-tail-arrays", &[0, 1, 0, 1]);
    compare_sanitized_program("mutual-tail-tuple", "");
    compare_sanitized_program("mutual-tail-forward", "");
    compare_sanitized_program("mutual-tail-computed", "");
    compare_sanitized_program("mutual-tail-unreachable", "");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", "tests/programs/mutual-tail-arrays.alu"])
        .output()
        .unwrap();
    let c = String::from_utf8(dump.stdout).unwrap();
    // Two bytes in the caller plus the larger of the two tail frames.
    assert!(c.contains("arrays[1048579]"), "{c}");
}

#[test]
fn joined_bound_keeps_the_chosen_bytes_without_a_runtime_helper() {
    check_guarded_output("joined-bound", 5, &["wxy", "abc"]);
}

#[test]
fn guard_width_compares_unsigned_bytes_and_full_width_counts() {
    compare_sanitized_program("guard-width", "L\nR\nS\nB\nB\nA\nW\n");
}

#[test]
fn slice_results_return_named_views_across_two_frames() {
    compare_sanitized_program("split-result-named", "T.\n..HT.!\n");
}

#[test]
fn record_slices_keep_the_element_views_and_snapshot_the_values() {
    compare_sanitized_program("record-slice", "");
}

#[test]
fn specialized_trait_methods_return_records_and_enums() {
    compare_sanitized_program("trait-values", "");
}

#[test]
fn fieldless_values_preserve_their_family_when_used_as_causes() {
    compare_sanitized_program("enum-cause", "");
}

#[test]
fn wrapped_transfer_preserves_both_words_and_their_tags() {
    compare_sanitized_program("wrapped-transfer", "");
}

#[test]
fn nested_cause_preserves_both_variant_tags_and_scalar_union_members() {
    compare_sanitized_program("nested-cause", "");
}

#[test]
fn nested_cause_keeps_the_last_encodable_payload_variant() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("last.alu");
    let exe = dir.path().join("last");
    let mut variants = (0..254).map(|i| format!("V{i}, ")).collect::<String>();
    for expected in [true, false] {
        let source = format!(
            r#"
            enum Wrapped {{ Detail(Issue) }}
            enum Issue {{ {variants} Bad(u64) }}
            fn check(r: Result<Unit, Issue>) -> Int {{
                match move r {{
                    Ok(_) => 1,
                    Err(Issue.Bad(n)) => match n == 18446744073709551615 {{ true => 0, false => 2 }},
                    Err(_) => 3,
                }}
            }}
            fn main(argv: &[Bytes]) -> Int {{
                let r: Result<Unit, Wrapped> = Err(Wrapped.Detail(Issue.Bad(18446744073709551615)));
                match move r {{
                    Ok(_) => 4,
                    Err(Wrapped.Detail(issue)) => check(Err(move issue)),
                }}
            }}"#
        );
        fs::write(&file, source).unwrap();
        let dump = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&file)
            .output()
            .unwrap();
        let reference = Command::new(ALUNAN).arg("run").arg(&file).output().unwrap();
        if expected {
            assert!(reference.status.success(), "{reference:?}");
            assert!(dump.status.success());
            sanitize(&dump.stdout, &exe);
            assert_eq!(Command::new(&exe).output().unwrap(), reference);
        } else {
            assert_eq!(reference, dump);
            assert!(String::from_utf8_lossy(&dump.stderr).contains("first 255 variants"));
        }
        variants.push_str("Last, ");
    }
}

#[path = "support/let_else.rs"]
mod let_else;

#[test]
fn let_else_releases_only_exited_native_scopes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.alu");
    fs::write(&file, let_else::attempt()).unwrap();
    check_attempts(file.to_str().unwrap(), "let-else-attempt", 3);
    fs::write(&file, let_else::send()).unwrap();
    check_send_exits(file.to_str().unwrap(), "let-else-send");
}

#[test]
fn match_block_preserves_releases_after_an_early_exit() {
    check_send_exits("tests/programs/match-block.alu", "match-block");
}

fn check_send_exits(source: &str, name: &str) {
    check_send_releases(
        source,
        name,
        &[
            ("8 0 0 0 2 2 no-pattern", 0, 2),
            ("8 0 0 0 1 1", 0, 1),
            ("8 1 0 0 1 0 no-pattern", 2, 0),
            ("8 2 0 0 2 1 no-pattern", 2, 1),
            ("8 0 0 1 1 1 no-pattern", 1, 0),
            ("8 0 0 2 2 2 no-pattern", 1, 1),
        ],
    );
}

#[test]
fn match_cause_inspects_a_borrow_and_then_moves_the_nested_error() {
    compare_sanitized_program("match-cause", "");
}

#[test]
fn ok_member_distinguishes_error_tags_and_preserves_narrowed_values() {
    compare_sanitized_program("ok-member", "");
}

#[test]
fn error_move_preserves_two_different_utf8_payloads() {
    compare_sanitized_program("error-move", "");
}

#[test]
fn file_borrow_appends_before_consuming_the_open_result() {
    let source = include_str!("programs/file-borrow.alu");
    check_directory(source, true);
    check_directory(
        &source.replace("save(file, argv[2])", "file.append(argv[2])"),
        true,
    );
}

#[test]
fn file_record_closes_once_through_nested_records_and_a_grant_callback() {
    for src in [
        include_str!("programs/file-record.alu"),
        include_str!("programs/file-record-grant.alu"),
    ] {
        check_directory(src, true);
    }
}

#[test]
fn typed_initializer_skips_untaken_operations_and_frees_the_selected_owner() {
    check_send_releases(
        "tests/programs/typed-initializer.alu",
        "typed-initializer",
        &[
            ("8 1 0 1 0 0 no-pattern", 0, 0),
            ("8 0 0 0 1 1", 0, 1),
            ("8 1 0 0 1 0", 2, 0),
            ("8 0 0 1 1 1", 1, 0),
        ],
    );
}

fn check_send_releases(source: &str, program: &str, cases: &[(&str, i32, usize)]) {
    let exe = executable(program);
    sanitized_command(source, &exe);
    for &(args, status, lines) in cases {
        let out = Command::new(&exe)
            .args(args.split_whitespace())
            .env("ALUNAN_TEST_FIRST_SIZE", "4")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{args}: {out:?}");
        assert_eq!(out.stdout, b"sent\n".repeat(lines));
        assert!(out.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn finish_file_preserves_the_cleanup_cause_and_file_through_propagation() {
    for source in [
        include_str!("programs/finish-file.alu"),
        include_str!("programs/finish-file-record.alu"),
    ] {
        check_directory(source, true);
        check_directory(&source.replace("argv[2], true)", "argv[2], false)"), true);
    }
}

#[test]
fn host_capability_checks_only_dynamic_keys_and_routes_unmodified_bytes() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let src = "tests/programs/host-capability.alu";
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("host");
    let c = counted_matcher(src.as_ref(), "topicMatches<Metrics>");
    let harness = format!(
        "#define ALUNAN_EMBEDDED\n{c}\n{}",
        include_str!("capability_host.c")
    );
    sanitize(harness.as_bytes(), &exe);
    let data = OsStr::from_bytes(b"x\xff");
    for (key, fail, status, calls) in [
        (
            "app/hits",
            "0",
            0,
            &b"1app/hits:x\xff\n2app/count:one\n"[..],
        ),
        ("app/", "0", 0, b"1app/:x\xff\n2app/count:one\n"),
        ("app", "0", 1, b""),
        ("", "0", 1, b""),
        ("audit/hits", "0", 1, b""),
        ("app/hits", "1", 2, b"1app/hits:x\xff\n"),
        ("app/hits", "2", 2, b"1app/hits:x\xff\n2app/count:one\n"),
    ] {
        let out = Command::new(&exe)
            .args([fail, key])
            .arg(data)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert_eq!(out.stdout, calls);
        assert_eq!(out.stderr, b"M");
    }
    let status = Command::new(ALUNAN)
        .args(["build", src, "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(status.status.success(), "{status:?}");
    for (key, code) in [("app/hits", 2), ("audit/hits", 1)] {
        let expected = Command::new(ALUNAN)
            .args(["run", src, key])
            .arg(data)
            .output()
            .unwrap();
        assert_eq!(expected.status.code(), Some(code));
        assert_eq!(
            Command::new(&exe).arg(key).arg(data).output().unwrap(),
            expected
        );
    }
}

#[test]
fn host_capability_local_handler_needs_only_its_declared_output() {
    let source = include_str!("programs/host-capability.alu")
        .replace(
            "fn main(",
            "handler Local implements Publish<Metrics> {
            fn send(out: &Publisher<Metrics>, topic: Topic<App>, data: Bytes)
                -> Result<Unit, SendError> needs Stdout {
                discard Stdout.line(data);
                Ok(())
            }
        }
        fn main(",
        )
        .replace("-> Int needs Publish<Metrics>", "-> Int needs Stdout")
        .replace(
            "match report(first, second, argv[1], argv[2]) {",
            "match handle report(first, second, argv[1], argv[2]) with Local {",
        );
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("local.alu");
    let source = format!("use std::io::*;\n{source}");
    fs::write(&file, source).unwrap();
    let exe = temp.path().join("local");
    let built = Command::new(ALUNAN)
        .arg("build")
        .arg(&file)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let args = ["app/hits", "message"];
    let result = Command::new(ALUNAN)
        .arg("run")
        .arg(&file)
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"message\none\n");
    assert_eq!(Command::new(&exe).args(args).output().unwrap(), result);
}

#[test]
fn trait_effect_dispatch_uses_both_handlers_and_stops_at_the_failed_write() {
    let exe = executable("trait-effect");
    sanitized_command("tests/programs/trait-effect.alu", &exe);
    for (args, status, bytes) in [
        ("8 0 0 0 0 2", 0, &b"bin\nbark\n"[..]),
        ("8 0 0 1 0 1", 1, b""),
        ("8 0 0 2 0 2", 2, b"bin\n"),
    ] {
        let out = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert_eq!(out.stdout, bytes);
        assert!(out.stderr.is_empty());
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn trait_exit_preserves_raised_and_returned_variants_across_dispatch() {
    compare_statuses("trait-exit", &[1, 2, 0, 4, 5, 0, 6]);
    compare_statuses("trait-exit-handler", &[1, 0, 0, 2]);
}

#[test]
fn private_field_cleanup_releases_on_direct_close_and_retry() {
    check_database_close("tests/programs/private-field.alu");
}

#[test]
fn recovery_value_reads_the_count_and_propagates_only_the_ticket_on_failure() {
    check_database_close("tests/programs/recovery-value.alu");
}

#[test]
fn recovery_pair_releases_the_returned_ticket_once_on_failure() {
    check_database_close("tests/programs/recovery-pair.alu");
}

fn check_database_close(program: &str) {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("retry");
    sanitized_command(program, &exe);
    for (args, status) in [
        ("8 0 0 0 1 0", 0),
        ("8 0 0 0 1 0 none", 2),
        ("8 1 0 0 1 0 none", 1),
    ] {
        let out = Command::new(&exe)
            .env("ALUNAN_TEST_FIRST_SIZE", "4")
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
    }
}

#[test]
fn private_field_methods_receive_hidden_storage_after_a_split_and_keep_the_source_loan() {
    compare_sanitized_program("private-field-rest", "count\n");
    compare_sanitized_program("private-field-view", "xx\n");
}

#[test]
fn private_field_finish_transfers_the_remainder_without_opening_it() {
    let source = include_str!("programs/finish-record.alu");
    let (build, rest) = source.split_once("fn close").unwrap();
    let (complete, rest) = rest.split_once("fn consume").unwrap();
    let (consume, main) = rest.split_once("fn main").unwrap();
    let library = format!("{build}pub fn consume{consume}")
        .replace("fn build", "pub fn build")
        .replace("{ count: usize", "{ pub count: usize");
    let source = format!(
        "use alloc::*; use std::io::*; import \"library.alu\";\nfn close{complete}fn main{main}"
    )
    .replace("p.data.len() == 4 && ", "");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("caller.alu");
    let exe = dir.path().join("program");
    fs::write(dir.path().join("library.alu"), library).unwrap();
    fs::write(&file, source).unwrap();
    sanitized_command(file.to_str().unwrap(), &exe);
    for (args, status) in [("8 0 0 0 1 1 none", 0), ("8 0 0 0 1 1", 2)] {
        let out = Command::new(&exe)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        assert_eq!(out.stdout, b"sent\n");
        let mut run = Command::new(ALUNAN);
        run.arg("run").arg(&file);
        if status == 2 {
            run.arg("fail");
        }
        assert_eq!(run.output().unwrap(), out);
    }
}

#[test]
fn finish_recovery_keeps_the_count_or_work_error_alongside_the_ticket() {
    compare_statuses("finish-recovery", &[0, 2, 3, 4]);
    check_database_close("tests/programs/finish-recovery-direct.alu");
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("retry");
    sanitized_command("tests/programs/finish-recovery.alu", &exe);
    for (count, code) in [0, 2, 3, 4].into_iter().enumerate() {
        for (fail, status) in [("0", code), ("1", 1)] {
            let out = Command::new(&exe)
                .env("ALUNAN_TEST_FIRST_SIZE", "4")
                .args(["8", fail, "0", "0", "1", "0", "--"])
                .args(vec!["x"; count])
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(status), "{out:?}");
            assert!(out.stdout.is_empty() && out.stderr.is_empty());
        }
    }
}

#[test]
fn slice_results_import_preserves_subrange_writes_through_the_library_call() {
    compare_sanitized_program("split-result-import", "cdef\n<A!cdef>\n");
}

#[test]
fn finish_recovery_callback_releases_the_original_allocation() {
    check_database_close("tests/programs/finish-recovery-callback.alu");
}

#[test]
fn inline_recovery_infers_the_later_allocator_and_the_callback_parameter() {
    compare_statuses("inline-recovery", &[0]);
    compare_statuses("inline-recovery-callback", &[0]);
}

#[test]
fn buffer_pair_releases_only_acquired_blocks_in_order() {
    check_release_order(
        "tests/programs/buffer-pair.alu",
        "4",
        &[
            ("8 1 0 0 1 0", 1, "", ""),
            ("8 2 0 0 2 0", 1, "1", ""),
            ("8 0 0 0 2 0 none", 2, "21", ""),
            ("8 0 0 1 2 1", 3, "12", ""),
            ("8 0 0 2 2 2", 3, "12", "left\n"),
            ("8 0 0 0 2 2", 0, "12", "left\nright\n"),
        ],
    );
}

#[test]
fn buffer_pair_finish_returns_both_values_when_close_fails() {
    check_release_order(
        "tests/programs/buffer-pair-finish.alu",
        "2",
        &[
            ("8 0 0 0 2 2 none", 0, "21", "hi\nsent\n"),
            ("8 1 0 0 1 0 none", 1, "", ""),
            ("8 2 0 0 2 0 none", 1, "1", ""),
            ("8 0 0 0 2 2", 2, "21", "hi\nsent\n"),
            ("8 1 0 0 1 0", 3, "", ""),
            ("8 2 0 0 2 0", 3, "1", ""),
        ],
    );
}

fn check_release_order(source: &str, first: &str, cases: &[(&str, i32, &str, &str)]) {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("pair");
    sanitized_command(source, &exe);
    for &(args, status, order, stdout) in cases {
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_FIRST_SIZE", first)
            .env("ALUNAN_TEST_RELEASE_ORDER", order)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(native.status.code(), Some(status), "{native:?}");
        assert_eq!(native.stdout, stdout.as_bytes());
        assert!(native.stderr.is_empty());
    }
}

#[test]
fn pair_pattern_mutation_reaches_the_transferred_owner() {
    check_release_order(
        "tests/programs/pair-pattern.alu",
        "4",
        &[
            ("8 1 0 0 1 0", 1, "", ""),
            ("8 2 0 0 2 0", 1, "1", ""),
            ("8 0 0 0 2 2", 0, "21", "hi\n\n"),
            ("8 0 0 1 2 2", 0, "21", "\n"),
        ],
    );
}

#[test]
fn named_release_keeps_the_owning_result_until_the_last_write() {
    check_release_order(
        "tests/programs/named-release.alu",
        "2",
        &[
            ("8 1 0 0 1 0", 1, "", ""),
            ("8 2 0 0 2 0", 1, "1", ""),
            ("8 3 0 0 3 0", 1, "21", ""),
            ("8 0 0 1 3 1", 2, "231", ""),
            ("8 0 0 2 3 2", 2, "231", "hi\n"),
            ("8 0 0 0 3 2", 0, "231", "hi\nsent!\n"),
        ],
    );
}

#[test]
fn pair_reborrow_swaps_both_blocks_before_deferred_release() {
    check_release_order(
        "tests/programs/pair-reborrow.alu",
        "4",
        &[
            ("8 1 0 0 1 0", 1, "", ""),
            ("8 2 0 0 2 0", 1, "1", ""),
            ("8 0 0 1 2 1", 2, "21", ""),
            ("8 0 0 2 2 2", 2, "21", "right\n"),
            ("8 0 0 0 2 2", 0, "21", "right\nleft\n"),
        ],
    );
}

#[test]
fn inline_failure_passes_the_error_once_to_functions_and_callbacks() {
    compare_sanitized_program("inline-failure", "reason\nnext\nmatched\n");
    compare_sanitized_program("inline-failure-callback", "");
}

#[test]
fn inline_retry_preserves_the_private_ticket_until_final_release() {
    check_database_close("tests/programs/inline-retry.alu");
}

#[test]
fn predicate_alias_preserves_guard_results_in_both_directions() {
    let source = "tests/programs/predicate-alias.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("choose");
    let c = Command::new(ALUNAN)
        .args(["dump-c", source])
        .output()
        .unwrap();
    assert!(c.status.success(), "{c:?}");
    sanitize(&c.stdout, &exe);
    for (left, right, expected) in [
        ("first", "second", "first\n"),
        ("#invalid", "second", "second\n"),
        ("", "", "fallback\n"),
        ("#", "#", "fallback\n"),
    ] {
        let output = Command::new(ALUNAN)
            .args(["run", source, left, right])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected.as_bytes());
        assert_eq!(
            output,
            Command::new(&exe).args([left, right]).output().unwrap()
        );
    }
}

#[test]
fn explicit_discard_propagates_only_the_marked_failure_and_sends_once() {
    compare_sanitized_program("explicit-discard", "second\n");
    let exe = executable("discard-failure");
    sanitized_command("tests/programs/explicit-discard.alu", &exe);
    let output = Command::new(&exe)
        .args(["8", "0", "0", "1", "0", "1"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    fs::remove_file(exe).unwrap();
}

#[test]
fn io_variant_distinguishes_named_and_other_host_failures() {
    let exe = executable("io-variant");
    let source = "tests/programs/io-variant.alu";
    sanitized_command(source, &exe);
    for (args, reason, status) in [
        ("8 0 0 0 1 1", "", 0),
        ("8 0 0 1 1 1", "pipe", 6),
        ("8 0 0 1 1 1", "full", 7),
        ("8 0 0 1 1 1", "denied", 8),
        ("8 1 0 0 1 0", "", 9),
        ("8 0 1 0 0 0", "", 11),
    ] {
        let output = Command::new(&exe)
            .args(args.split_whitespace())
            .env("ALUNAN_TEST_WRITE_ERROR", reason)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert!(output.stderr.is_empty());
        if status == 0 {
            assert_eq!(output.stdout, b"done\n");
            assert_eq!(output, run(Command::new(ALUNAN).args(["run", source]), b""));
        } else {
            assert!(output.stdout.is_empty());
        }
    }
    fs::remove_file(exe).unwrap();
}

#[test]
fn length_guard_preserves_only_the_loop_choice_and_write_conditions() {
    check_guarded_output("length-guard", 3, &["L\nL\nR\nR\nR\nR"]);
    check_guarded_output("length-guard-join", 4, &["L\nL\nR\nR\nL\nL"]);
}

#[test]
fn borrow_contract_checks_the_write_without_adding_a_runtime_test() {
    check_guarded_output("borrow-contract-literal", 0, &["xx\nxx!"]);
    check_guarded_output("borrow-contract-helper", 0, &["\n!x\n!x!x"]);
    check_guarded_output("borrow-contract", 2, &["xx\nxx!x\nL\nR"]);
}

#[test]
fn prefix_contract_preserves_the_checked_view_without_an_extra_copy() {
    compare_sanitized_program("prefix-contract", "alun\nfallback\nfallback\n");
}

#[test]
fn selected_storage_preserves_both_owners_through_read_and_failure() {
    for name in ["selected-storage", "selected-storage-text"] {
        check_guarded_output(name, 2, &["right", "left"]);
        let source = format!("tests/programs/{name}.alu");
        let exe = executable(name);
        sanitized_command(&source, &exe);
        for (extra, selected) in [(false, 2), (true, 1)] {
            for (allocation, write, order) in [(0, 0, "21"), (1, 0, "2"), (2, 0, "1"), (0, 1, "21")]
            {
                let mut cmd = Command::new(&exe);
                cmd.env("ALUNAN_TEST_RELEASE_ORDER", order).args([
                    "8",
                    &allocation.to_string(),
                    "0",
                    &write.to_string(),
                    "2",
                    "1",
                    "--",
                ]);
                if extra {
                    cmd.arg("first");
                }
                let output = cmd.output().unwrap();
                assert!(
                    output.status.success() && output.stderr.is_empty(),
                    "{output:?}"
                );
                let expected = if write != 0 {
                    ""
                } else if selected == allocation {
                    "\n"
                } else if extra {
                    "left\n"
                } else {
                    "right\n"
                };
                assert_eq!(output.stdout, expected.as_bytes(), "{output:?}");
            }
        }
        fs::remove_file(exe).unwrap();
    }
}

#[test]
fn fallible_finite_cursor_distinguishes_zero_and_255_from_exhaustion() {
    compare_statuses("fallible-finite-cursor", &[0]);
}

#[test]
fn lending_cursor_yields_overlapping_pairs_and_releases_the_cursor_at_last_use() {
    compare_statuses("lending-cursor", &[0]);
}

#[test]
fn value_cursor_stops_at_zero_and_resumes_without_read_ahead() {
    compare_statuses("value-cursor", &[0]);
}

#[test]
fn prefix_cursor_limits_pulls_and_resumes_after_break() {
    compare_statuses("prefix-cursor", &[0]);
}

#[test]
fn prefix_cursor_stops_polling_a_source_that_resumes_after_none() {
    let (adapter, _) = include_str!("programs/prefix-cursor.alu")
        .split_once("fn main")
        .unwrap();
    let mut source = adapter.replace(
        "Some(self.data[i])",
        "if i == 1 { return None; } Some(self.data[i])",
    );
    source.push_str(
        r#"
        fn main(argv: &[Bytes]) -> Int {
            let mut first = prefix(b"abc", 4);
            match first.next() {
                Some(byte) => { if byte != b'a' { return 1; } },
                None => { return 2; },
            };
            match first.next() { Some(_) => { return 3; }, None => {} };
            match first.next() { Some(_) => { return 4; }, None => {} };
            for byte from first.next() { return 5; }
            let { inner, left } = move first;
            if inner.at != 2 { return 6; }
            let mut source = move inner;
            match source.next() { Some(byte) => { if byte == b'c' { return 0; } 7 }, None => 8 }
        }
    "#,
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("resume.alu");
    fs::write(&file, source).unwrap();
    compare_file_statuses("prefix-resume", file.to_str().unwrap(), &[0]);
}

#[test]
fn loop_progress_reduction_matches_a_reference_through_the_break_boundary() {
    let statuses = (1..=24)
        .map(|input| {
            let (mut left, mut right) = (input, 0);
            while left > 1 || right > 1 {
                if left >= 2 {
                    if right >= 10 {
                        break;
                    }
                    left -= 2;
                    right += 1;
                } else {
                    right -= 2;
                    left += 1;
                }
            }
            i32::from(left != 0)
        })
        .collect::<Vec<_>>();
    compare_statuses("loop-progress-sum", &statuses);
}

#[test]
fn loop_progress_target_accepts_starts_below_at_and_above_each_target() {
    compare_statuses("loop-progress-target", &[0; 7]);
}

#[test]
fn finish_recovery_releases_both_owners_after_close_and_output_failures() {
    for (source, text, order) in [
        ("tests/programs/finish-recovery-buffer.alu", "saved\n", "12"),
        ("tests/programs/finish-recovery-string.alu", "café\n", "21"),
    ] {
        check_release_order(
            source,
            "4",
            &[
                ("8 1 0 0 1 0 none", 1, "", ""),
                ("8 2 0 0 2 0 none", 2, "1", ""),
                ("8 0 0 0 2 1 none", 0, "12", text),
                ("8 0 0 1 2 1 none", 0, "12", ""),
                ("8 1 0 0 1 0", 1, "", ""),
                ("8 2 0 0 2 0", 4, "1", ""),
                ("8 0 0 0 2 1", 3, order, text),
                ("8 0 0 1 2 1", 3, order, ""),
            ],
        );
    }
}

#[test]
fn recovery_storage_releases_the_original_block_after_either_transfer() {
    check_release_order(
        "tests/programs/recovery-storage.alu",
        "4",
        &[
            ("8 0 0 0 1 0 none", 0, "1", ""),
            ("8 0 0 0 1 0", 2, "1", ""),
            ("8 1 0 0 1 0 none", 1, "", ""),
            ("8 1 0 0 1 0", 1, "", ""),
        ],
    );
}

#[test]
fn inline_finish_preserves_argument_order_and_releases_after_failed_writes() {
    compare_statuses("inline-finish-union", &[0, 2, 3, 4, 5]);
    check_release_order(
        "tests/programs/inline-finish.alu",
        "4",
        &[
            ("8 1 0 0 1 0 --", 1, "", ""),
            ("8 2 0 0 2 1 --", 4, "1", "next\n"),
            ("8 0 0 0 2 2 --", 0, "12", "next\nsaved\n"),
            ("8 0 0 1 2 2 --", 0, "12", "saved\n"),
            ("8 0 0 2 2 2 --", 0, "12", "next\n"),
            ("8 0 0 0 1 2 -- a", 4, "1", "work\nnext\n"),
            ("8 0 0 0 1 2 -- a b", 2, "1", "work\nnext\n"),
        ],
    );
}

#[test]
fn selected_storage_views_keep_the_arena_separate_from_host_allocations() {
    check_release_order(
        "tests/programs/selected-storage-views.alu",
        "4",
        &[
            ("8 0 0 0 1 1 none", 0, "1", "right\n"),
            ("8 1 0 0 1 1 none", 0, "", "right\n"),
            ("8 0 0 0 1 1", 0, "1", "left\n"),
            ("8 1 0 0 1 1", 0, "", "\n"),
            ("8 0 0 1 1 1", 0, "1", ""),
        ],
    );
}

#[test]
fn selected_storage_clear_changes_only_the_chosen_field() {
    check_guarded_output("selected-storage-mut-result", 3, &["right", "left"]);
    check_guarded_output("selected-storage-mut-method", 1, &["left\n", "\nright"]);
    check_guarded_output(
        "selected-storage-mut",
        1,
        &["right\n\nleft\n", "left\n\n\nright"],
    );
    check_guarded_output("selected-storage-mut-text", 4, &["right", "left"]);
    check_release_order(
        "tests/programs/selected-storage-mut.alu",
        "4",
        &[
            ("8 0 0 0 2 4 none", 0, "21", "right\n\nleft\n\n"),
            ("8 2 0 0 2 4 none", 0, "1", "\n\nleft\n\n"),
            ("8 0 0 0 2 4", 0, "21", "left\n\n\nright\n"),
            ("8 1 0 0 2 4", 0, "2", "\n\n\nright\n"),
            ("8 0 0 1 2 4", 0, "21", "\n\nright\n"),
        ],
    );
}

#[test]
fn selected_storage_append_keeps_the_prefix_if_growth_fails() {
    check_guarded_output("selected-storage-return", 1, &["Rhi", "Lhi"]);
    check_guarded_output(
        "selected-storage-append",
        2,
        &["!\neastwest", "westeast\n!"],
    );
    check_guarded_output("selected-storage-append-text", 2, &["\né", "é\n"]);
    check_release_order(
        "tests/programs/selected-storage-append.alu",
        "4",
        &[
            ("8 0 0 0 3 2 none", 0, "231", "!\neastwest\n"),
            ("8 1 0 0 2 2 none", 0, "2", "\neast\n"),
            ("8 2 0 0 3 2 none", 0, "31", "!\nwest\n"),
            ("8 3 0 0 3 2 none", 0, "21", "!\neast\n"),
            ("8 0 0 0 3 2", 0, "123", "westeast\n!\n"),
            ("8 1 0 0 3 2", 0, "23", "east\n!\n"),
            ("8 2 0 0 2 2", 0, "1", "west\n\n"),
            ("8 3 0 0 3 2", 0, "21", "west\n!\n"),
            ("8 0 0 1 3 2", 0, "123", "!\n"),
        ],
    );
    check_release_order(
        "tests/programs/selected-storage-append-text.alu",
        "3",
        &[
            ("8 1 0 0 1 2", 0, "", "\n\n"),
            ("8 0 0 0 1 2", 0, "1", "é\n\n"),
        ],
    );
}

#[path = "support/field_loans.rs"]
mod field_loans;

#[test]
fn ownership_model_native_selected_fields_match_each_concrete_path() {
    let suite = field_loans::suite(|_| {});
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("choices.alu");
    fs::write(&file, &suite.program).unwrap();
    let exe = dir.path().join("choices");
    sanitized_command(file.to_str().unwrap(), &exe);
    for (n, expected) in suite.output.iter().enumerate() {
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_RELEASE_ORDER", "21")
            .args([
                "8",
                "0",
                "0",
                "0",
                "2",
                &expected.lines().count().to_string(),
                "--",
            ])
            .args(vec!["x"; n])
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        suite.check_output(n, &native.stdout);
        assert!(native.stderr.is_empty());
    }
}

#[path = "support/cleanup.rs"]
mod cleanup;

#[test]
fn ownership_model_native_cleanup_releases_the_expected_allocations() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cleanup.alu");
    let exe = dir.path().join("cleanup");
    for case in cleanup::cases().into_iter().chain(cleanup::transfers()) {
        if !case.errors.is_empty() {
            continue;
        }
        fs::write(&file, &case.source).unwrap();
        sanitized_command(file.to_str().unwrap(), &exe);
        for run in case.runs {
            let native = Command::new(&exe)
                .env("ALUNAN_TEST_RELEASE_ORDER", run.releases)
                .args(
                    [
                        8,
                        run.fail_alloc,
                        0,
                        run.fail_write,
                        run.requests,
                        run.writes,
                    ]
                    .map(|n| n.to_string()),
                )
                .arg("--")
                .args(run.fail_close.then_some("fail"))
                .output()
                .unwrap();
            assert_eq!(
                native.status.code(),
                Some(i32::from(run.status)),
                "{}\n{native:?}",
                case.source
            );
            assert_eq!(native.stdout, run.output.as_bytes(), "{}", case.source);
            assert!(native.stderr.is_empty(), "{native:?}");
        }
    }
}

#[test]
fn ownership_model_native_renews_and_releases_each_loop_result() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("loop.alu");
    for (source, [zero, one, two]) in field_loans::result_loops() {
        fs::write(&file, source).unwrap();
        check_release_order(
            file.to_str().unwrap(),
            "4",
            &[
                ("8 0 0 0 0 0 --", 0, "", zero),
                ("8 0 0 0 2 1 -- x", 0, "21", one),
                ("8 0 0 0 4 2 -- x x", 0, "2143", two),
            ],
        );
    }
}

#[path = "support/nested_ranges.rs"]
mod nested_ranges;

#[test]
fn ownership_model_native_writes_preserve_nested_aliases() {
    let (source, output) = nested_ranges::suite(|_, _| {});
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ranges.alu");
    fs::write(&file, source).unwrap();
    let args = format!("8 0 0 0 0 {} --", output.lines().count());
    check_release_order(file.to_str().unwrap(), "0", &[(&args, 0, "", &output)]);
}

fn sanitized_arena(
    path: &str,
    sizes: &[i32],
    releases: usize,
    resets: usize,
    exe: &std::path::Path,
) {
    let dump = Command::new(ALUNAN)
        .args(["dump-c", path])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let c = String::from_utf8(dump.stdout).unwrap();
    let arena = include_str!("../src/adr_0039_native_backend/arena.c");
    let (prefix, body) = c.split_once(arena).unwrap();
    let counters = include_str!("native_arena.c");
    let host = include_str!("native_host.c").replace(
        "return status;",
        &format!("check_arena({releases}, {resets}); return status;"),
    );
    let sizes = sizes
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let instrumented = format!(
        r#"#define main run_program
{prefix}{arena}
static int sizes[] = {{{sizes}}};
{counters}
{body}
{host}
"#
    );
    sanitize(instrumented.as_bytes(), exe);
}

#[test]
fn ownership_model_native_arena_releases_follow_swapped_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("arena.alu");
    let exe = dir.path().join("arena");
    let source = include_str!("programs/arena-swap.alu");
    // Requests 1 and 5 hold the marker and the new contents after reset.
    // Request 4 replaces the block now in a, or fails with three bytes.
    for (capacity, cases) in [
        (3, [("3251", "a\nb\nnew\nK\n"), ("2351", "b\na\nnew\nK\n")]),
        (
            4,
            [("23451", "a+\nb\nnew\nK\n"), ("32451", "b+\na\nnew\nK\n")],
        ),
    ] {
        fs::write(
            &file,
            source.replace("fixed(4)", &format!("fixed({capacity})")),
        )
        .unwrap();
        sanitized_arena(
            file.to_str().unwrap(),
            &[1, 1, 1, 2, 3],
            cases[0].0.len(),
            2,
            &exe,
        );
        for (swap, (order, output)) in cases.into_iter().enumerate() {
            let native = Command::new(&exe)
                .env("ALUNAN_TEST_ARENA_ORDER", order)
                .args(["8", "0", "0", "0", "0", "4", "--"])
                .args((swap == 1).then_some("swap"))
                .output()
                .unwrap();
            assert!(native.status.success(), "{native:?}");
            assert_eq!(native.stdout, output.as_bytes());
            assert!(native.stderr.is_empty(), "{native:?}");
        }
    }
}

#[path = "support/exit_scopes.rs"]
mod exit_scopes;

#[test]
fn ownership_model_native_traces_cleanup_across_catches_and_abort() {
    for source in exit_scopes::programs() {
        check_exit_scopes(&source, &exit_scopes::RUNS);
    }
}

#[test]
fn fallible_cursor_releases_the_body_before_the_catch_and_the_owner_after() {
    check_exit_scopes(exit_scopes::CURSOR, &exit_scopes::CURSOR_RUNS);
}

fn check_exit_scopes(source: &str, runs: &[exit_scopes::Run]) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("exits.alu");
    let exe = dir.path().join("exits");
    fs::write(&file, source).unwrap();
    let dump = Command::new(ALUNAN)
        .arg("dump-c")
        .arg(&file)
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    let harness = format!(
        "#define main run_program\n#define TRACE_RELEASES\n{}\n{}",
        String::from_utf8(dump.stdout).unwrap(),
        include_str!("abort_host.c")
    );
    sanitize(harness.as_bytes(), &exe);
    for (n, (status, events, requests)) in runs.iter().copied().enumerate() {
        let native = Command::new(&exe).args(vec!["x"; n]).output().unwrap();
        assert_eq!(
            native.status.code(),
            Some(status.unwrap_or(134).into()),
            "{native:?}"
        );
        assert_eq!(native.stdout, events.as_bytes());
        let hooks = match (requests, status) {
            (1, _) => "AFE",
            (_, None) => "AA",
            _ => "AAFFE",
        };
        assert_eq!(native.stderr, hooks.as_bytes());
    }
}

#[test]
fn ownership_model_native_branch_releases_the_owner_on_each_reaching_path() {
    check_release_order(
        "tests/programs/branch-owner.alu",
        "5",
        &[
            ("8 0 0 0 1 2 --", 0, "1", "xx\nsaved\n"),
            ("8 0 0 0 1 1 -- x", 0, "1", "short\n"),
            ("8 0 0 0 1 1 -- x y", 0, "1", "saved\n"),
        ],
    );
}

#[test]
fn chained_cleanup_native_checks_each_allocation_and_write_failure() {
    let mut cases = vec![];
    for args in ["--", "-- x", "-- x y"] {
        for (host, status, order, out) in [
            ("8 1 0 0 1 0", 1, "", ""),
            ("8 2 0 0 2 0", 1, "1", ""),
            ("8 0 0 1 2 1", 2, "21", ""),
            ("8 0 0 2 2 2", 2, "21", "left\n"),
            ("8 0 0 0 2 2", 0, "21", "left\nright\n"),
        ] {
            cases.push((format!("{host} {args}"), status, order, out));
        }
    }
    let inputs = cases
        .iter()
        .map(|(args, code, order, out)| (args.as_str(), *code, *order, *out))
        .collect::<Vec<_>>();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chained-cleanup.alu");
    for source in cleanup::chained() {
        fs::write(&file, source).unwrap();
        check_release_order(file.to_str().unwrap(), "4", &inputs);
    }
}

#[test]
fn ownership_model_loop_releases_the_blocks_owned_at_exit() {
    let exe = executable("swap-loop");
    sanitized_command("tests/programs/swap-loop.alu", &exe);
    for (count, (order, output)) in [
        ("21", ""),
        ("12", "a\nb\n"),
        ("21", "a\nb\nb\na\n"),
        ("12", "a\nb\nb\na\na\nb\n"),
    ]
    .into_iter()
    .enumerate()
    {
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_RELEASE_ORDER", order)
            .args(["8", "0", "0", "0", "2", &(2 * count).to_string(), "--"])
            .args(&["step"; 3][..count])
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        assert_eq!(native.stdout, output.as_bytes());
        assert!(native.stderr.is_empty(), "{native:?}");
    }
}

#[path = "support/arena_join.rs"]
mod arena_join;

#[test]
fn ownership_model_growth_releases_each_request_in_its_own_arena() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("join.alu");
    let exe = dir.path().join("join");
    for case in arena_join::programs() {
        fs::write(&file, &case.source).unwrap();
        for owner in [0, 1] {
            let arena_join::Run {
                releases: order,
                output,
                ..
            } = case.run(owner);
            sanitized_arena(file.to_str().unwrap(), &[1, 1, 2], order.len(), 2, &exe);
            let native = Command::new(&exe)
                .env("ALUNAN_TEST_ARENA_ORDER", order)
                .env("ALUNAN_TEST_GROW", owner.to_string())
                .args(["8", "0", "0", "0", "0", "2", "--"])
                .args((owner == 0).then_some("left"))
                .output()
                .unwrap();
            assert!(native.status.success(), "{native:?}");
            assert_eq!(native.stdout, output.as_bytes());
            assert!(native.stderr.is_empty(), "{native:?}");
        }
    }
}

#[test]
fn record_arenas_release_each_successful_field_before_its_pool_resets() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("record-arenas.alu");
    let exe = dir.path().join("record-arenas");
    let source = include_str!("programs/record-arenas.alu");
    for (first, second, order, expected) in [
        (4, 5, "12", "data\nlabel\n"),
        (3, 5, "2", "\nlabel\n"),
        (4, 4, "1", "data\n\n"),
        (3, 4, "", "\n\n"),
    ] {
        fs::write(
            &file,
            source
                .replace("fixed(4)", &format!("fixed({first})"))
                .replace("fixed(5)", &format!("fixed({second})")),
        )
        .unwrap();
        let path = file.to_str().unwrap();
        let interpreted = Command::new(ALUNAN).args(["run", path]).output().unwrap();
        assert!(interpreted.status.success(), "{interpreted:?}");
        assert_eq!(interpreted.stdout, expected.as_bytes());
        sanitized_arena(path, &[4, 5], order.len(), 2, &exe);
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_ARENA_ORDER", order)
            .args(["8", "0", "0", "0", "0", "2"])
            .output()
            .unwrap();
        assert_eq!(native, interpreted);
    }
}

#[test]
fn ownership_model_growth_reuses_the_original_address_for_request_four() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("growth.alu");
    let exe = dir.path().join("growth");
    for (source, cleanup) in arena_join::repeated_programs() {
        fs::write(&file, source).unwrap();
        let dump = Command::new(ALUNAN)
            .arg("dump-c")
            .arg(&file)
            .output()
            .unwrap();
        assert!(dump.status.success(), "{dump:?}");
        let c = format!(
            "#define main run_program\n{}\n{}",
            String::from_utf8(dump.stdout).unwrap(),
            include_str!("native_growth.c")
        );
        sanitize(c.as_bytes(), &exe);
        for succeeds in arena_join::OUTCOMES {
            let expected = arena_join::repeated(cleanup, succeeds);
            let [first, second] = succeeds.map(u8::from);
            let native = Command::new(&exe)
                .arg(format!("{first}{second}"))
                .output()
                .unwrap();
            assert_eq!(String::from_utf8(native.stderr).unwrap(), expected.trace);
            assert_eq!(native.stdout, expected.output.as_bytes());
            assert!(native.status.success());
        }
    }
}

#[path = "support/if_let.rs"]
mod if_let;

#[test]
fn if_let_and_match_release_the_same_native_buffers_before_resuming() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("attempt.alu");
    for source in if_let::attempts() {
        fs::write(&file, source).unwrap();
        check_attempts(file.to_str().unwrap(), "if-let-attempt", 3);
    }
}

#[test]
fn if_let_runs_only_reached_guards_and_reuses_the_proved_index() {
    check_guarded_output(
        "if-let",
        12,
        &["error", "A\nD\nmiss", "A\nB\nhit", "A\nB\nC\nD\nmiss"],
    );
}

#[test]
fn if_let_inspects_cursor_bytes_and_views_before_a_move() {
    compare_statuses("if-let-option", &[0]);
}

#[path = "support/deferred_parcel.rs"]
mod deferred_parcel;

#[test]
fn deferred_parcel_releases_each_request_before_reset() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("parcel.alu");
    let exe = dir.path().join("parcel");
    for source in deferred_parcel::programs() {
        for (first, second, sizes, order, fail, writes, status, output) in [
            (
                12,
                15,
                &[4, 5, 8, 10][..],
                "1243",
                "0",
                "2",
                0,
                "data+\nlabel!\n",
            ),
            (3, 15, &[4, 5, 1, 10], "243", "0", "2", 0, "+\nlabel!\n"),
            (12, 4, &[4, 5, 8, 1], "143", "0", "2", 0, "data+\n!\n"),
            (0, 15, &[4, 5, 1], "2", "0", "0", 1, ""),
            (12, 0, &[4, 5, 8, 1], "13", "0", "0", 1, ""),
            (0, 0, &[4, 5, 1], "", "0", "0", 1, ""),
            (4, 15, &[4, 5, 8], "21", "0", "0", 1, ""),
            (12, 5, &[4, 5, 8, 10], "123", "0", "0", 1, ""),
            (12, 15, &[4, 5, 8, 10], "1243", "2", "2", 2, "data+\n"),
        ] {
            fs::write(
                &file,
                source
                    .replace("fixed(12)", &format!("fixed({first})"))
                    .replace("fixed(15)", &format!("fixed({second})")),
            )
            .unwrap();
            sanitized_arena(file.to_str().unwrap(), sizes, order.len(), 2, &exe);
            let native = Command::new(&exe)
                .env("ALUNAN_TEST_ARENA_ORDER", order)
                .args(["8", "0", "0", fail, "0", writes])
                .output()
                .unwrap();
            assert_eq!(native.status.code(), Some(status), "{native:?}");
            assert_eq!(native.stdout, output.as_bytes());
            assert!(native.stderr.is_empty(), "{native:?}");
        }
    }
}

#[test]
fn worker_cuts_read_an_unaligned_sequence_after_a_three_byte_payload() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("cut-sequence");
    let dump = Command::new(ALUNAN)
        .args(["dump-c", "tests/library/cut-sequence.alu"])
        .output()
        .unwrap();
    assert!(dump.status.success(), "{dump:?}");
    sanitize(&dump.stdout, &exe);
    let output = Command::new(exe)
        .env("ALUNAN_THREADS", "all")
        .output()
        .unwrap();
    let expected = if std::thread::available_parallelism().unwrap().get() >= 2 {
        0
    } else {
        2
    };
    assert_eq!(output.status.code(), Some(expected), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn typed_sequence_shifts_unaligned_records_and_updates_a_full_block() {
    compare_sanitized_program("ordered-slots", "");
}

#[test]
fn typed_sequence_releases_each_block_on_success_and_failed_growth() {
    let source = "tests/programs/typed-sequence.alu";
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("typed-sequence");
    sanitized_command(source, &exe);
    let interpreted = Command::new(ALUNAN).args(["run", source]).output().unwrap();
    assert!(interpreted.status.success(), "{interpreted:?}");

    for (failure, requests, releases) in [
        ("0", "5", "12453"),
        ("1", "1", ""),
        ("2", "2", "1"),
        ("3", "3", "12"),
        ("4", "4", "123"),
        ("5", "5", "1243"),
    ] {
        let native = Command::new(&exe)
            .env("ALUNAN_TEST_RELEASE_ORDER", releases)
            .args(["8", failure, "0", "0", requests, "0"])
            .output()
            .unwrap();
        if failure == "0" {
            assert_eq!(native, interpreted);
        } else {
            assert_eq!(native.status.code(), Some(2), "{failure}: {native:?}");
            assert!(native.stderr.is_empty(), "{native:?}");
        }
    }
}
