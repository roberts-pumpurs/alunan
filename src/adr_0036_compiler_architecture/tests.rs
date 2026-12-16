use super::compile;
use crate::effects::HostOutput;
use std::io;

fn line() -> &'static str {
    crate::compiler::helpers(include_str!("../../examples/line.alu"))
}

fn rejects(source: &str, message: &str, site: &str) {
    let Err(err) = compile(source) else {
        panic!("accepted invalid program: {source}")
    };
    assert!(err.message.contains(message), "{}", err.message);
    assert_eq!(&source[err.span], site);
}

#[test]
fn report_runs_the_pilot_matcher_on_raw_bytes() {
    let grep = include_str!("../../examples/grep.alu");
    assert!(grep.ends_with(&line()[line().find("fn report(").unwrap()..]));
    assert!(grep.contains(&line()[..line().find("\n\n").unwrap()]));
    let program = compile(line()).unwrap();
    let reporter = program.reporter("visit");
    for (line, needle, expected) in [
        (&b"bark"[..], &b"ark"[..], true),
        (b"ark ark", b"ark", true),
        (b"ark", b"ark", true),
        (b"", b"ark", false),
        (b"ar", b"ark", false),
        (b"ARK", b"ark", false),
        (b"xx\0\xff", b"\0\xff", true),
        (b"aab", b"ab", true),
        (b"xxx", b"ark", false),
    ] {
        let mut output = Vec::new();
        assert_eq!(reporter.report(needle, line, &mut output), Ok(expected));
        let want = if expected {
            [line, b"\n"].concat()
        } else {
            vec![]
        };
        assert_eq!(output, want);
    }
}

#[test]
fn require_effect_at_the_request_and_at_the_call() {
    rejects(
        &line().replace(" needs Output", ""),
        "requires Output",
        "Output.line(line)",
    );
    let helper = "effect Output { fn line(bytes: Bytes) -> Result<Unit, WriteError>; } fn print(b: Bytes) -> Unit needs Output { discard Output.line(b); }";
    rejects(
        &format!("fn hidden(b: Bytes) -> Unit {{ print(b) }} {helper}"),
        "print requires Output",
        "print(b)",
    );
    rejects(
        "effect Output { fn line(bytes: Bytes) -> Result<Unit, WriteError>; } fn unused(b: Bytes) -> Unit { if false { discard Output.line(b); } }",
        "requires Output",
        "Output.line(b)",
    );
}

#[test]
fn check_signature_before_execution() {
    rejects(
        "fn f(x: Bytes) -> Bool { x.len() }",
        "expected Bool",
        "x.len()",
    );
    rejects(
        "fn f(x: Bytes) -> Bool { g(x) } fn g(x: Bool) -> Bool { x }",
        "expected Bool",
        "x",
    );
    rejects(
        "fn f() -> Bool { g() } fn g(x: Bool) -> Bool { x }",
        "expects 1",
        "g()",
    );
    rejects("fn f() -> Bool { true? }", "requires a Result", "?");
    rejects(
        "fn f(x: Bytes) -> Unit needs Stdout { Stdout.line(x)? }",
        "cannot propagate",
        "?",
    );
    rejects(
        "fn f(x: Bytes) -> Bool needs Stdout { Stdout.line(x); false }",
        "unused Result",
        "Stdout.line(x)",
    );
    rejects("fn f() -> Bool { unknown }", "unknown variable", "unknown");
}

struct BrokenPipe(usize);

impl HostOutput for BrokenPipe {
    fn line(&mut self, _: &[u8]) -> io::Result<()> {
        self.0 += 1;
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

#[test]
fn propagation_skips_the_next_request_but_discard_does_not() {
    for (first, count) in [("Stdout.line(a)?", 1), ("discard Stdout.line(a)", 2)] {
        let source = format!(
            "fn report(a: Bytes,b: Bytes) -> Result<Bool,WriteError> needs Stdout {{
            {first};
            Stdout.line(b)?;
            Ok(true)
        }}"
        );
        let p = compile(&source).unwrap();
        let mut handler = BrokenPipe(0);
        let result = p.reporter("report").report(b"a", b"b", &mut handler);
        assert_eq!(result, Err(io::ErrorKind::BrokenPipe));
        assert_eq!(handler.0, count);
    }
}

#[test]
fn short_circuit_skips_a_fallible_helper() {
    let p = compile(
        "fn noisy(s: Bytes) -> Result<Bool, WriteError> needs Stdout {
        Stdout.line(s)?;
        Ok(true)
    }
    fn report(a: Bytes,b: Bytes) -> Result<Bool, WriteError> needs Stdout {
        Ok(false && noisy(a)?)
    }",
    )
    .unwrap();
    let mut handler = BrokenPipe(0);
    assert_eq!(
        p.reporter("report").report(b"a", b"b", &mut handler),
        Ok(false)
    );
    assert_eq!(handler.0, 0);
}

#[test]
fn reject_unsafe_edits_to_the_real_loop() {
    for (old, new, message, site) in [
        (
            "if pattern.len() > line.len() {\n        return false;\n    }",
            "",
            "subtraction",
            "line.len() - pattern.len()",
        ),
        (
            "start <= line.len() - pattern.len()",
            "start + pattern.len() <= line.len()",
            "sum",
            "start + pattern.len()",
        ),
        (
            "i < pattern.len()",
            "i <= pattern.len()",
            "byte index",
            "line[start + i]",
        ),
        (
            "i < pattern.len() && line[start + i] == pattern[i]",
            "line[start + i] == pattern[i] && i < pattern.len()",
            "byte index",
            "line[start + i]",
        ),
        (
            "if i == pattern.len() {\n            return true;\n        }",
            "",
            "sum",
            "start += 1",
        ),
    ] {
        rejects(&line().replace(old, new), message, site);
    }
}

#[test]
fn a_loop_cannot_count_a_fresh_local_as_progress() {
    rejects(
        "fn f() -> Unit { while true { let mut n = 0; n += 1; } }",
        "loop progress",
        "true",
    );
    rejects(
        &line().replace("i += 1", "i += 0"),
        "loop progress",
        "i < pattern.len() && line[start + i] == pattern[i]",
    );
    rejects(
        "fn a() -> Bool { b() } fn b() -> Bool { a() }",
        "recursive",
        "a()",
    );
}

#[test]
fn invalid_source_is_a_diagnostic_including_at_eof() {
    for source in [
        "",
        "fn bad(",
        "fn bad() -> Bool {",
        "fn f() -> Bool { ☃ }",
        "// café\nfn f() -> Bool { true",
    ] {
        let Err(error) = compile(source) else {
            panic!("accepted incomplete program")
        };
        assert!(error.render("test.alu", source).contains("error:"));
    }
}

#[test]
fn compound_guards_skip_or_propagate_a_fallible_right_operand() {
    let src = r#"
        fn noisy(s: Bytes) -> Result<Bool, WriteError> needs Stdout {
            Stdout.line(s)?;
            Ok(false)
        }
        fn report(a: Bytes,b: Bytes) -> Result<Bool, WriteError> needs Stdout {
            Ok(a.len() == 0 || noisy(a)?)
        }
    "#;
    let program = compile(src).unwrap();
    let report = program.reporter("report");
    let mut handler = BrokenPipe(0);
    assert_eq!(report.report(b"", b"", &mut handler), Ok(true));
    assert_eq!(handler.0, 0);
    assert_eq!(
        report.report(b"x", b"", &mut handler),
        Err(io::ErrorKind::BrokenPipe)
    );
    assert_eq!(handler.0, 1);
    let no_permission = src
        .replace("a.len() == 0 ||", "true ||")
        .replace("needs Stdout {\n            Ok", "{\n            Ok");
    assert!(
        compile(&no_permission)
            .err()
            .unwrap()
            .message
            .contains("requires Stdout")
    );
}
