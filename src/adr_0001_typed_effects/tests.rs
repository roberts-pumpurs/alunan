use crate::compiler::compile;
use std::io;

const MATCHER: &str = include_str!("../../examples/line.alu");

fn reject(source: &str, message: &str) -> crate::diagnostic::Error {
    let Err(err) = compile(source) else {
        panic!("accepted {source}")
    };
    assert!(
        err.message.contains(message),
        "expected {message}, got {err:?}"
    );
    err
}

#[test]
fn broken_pipe_only_fails_on_a_match_and_requires_no_stdout() {
    let source = MATCHER.replace("with Terminal", "with BrokenPipe").replace(
        "Result<Bool, WriteError> needs Stdout",
        "Result<Bool, WriteError>",
    );
    let program = compile(&source).unwrap();
    let run = program.reporter().unwrap();
    let mut bytes = vec![];
    assert_eq!(run.report(b"oak", b"ark", &mut bytes), Ok(false));
    assert_eq!(
        run.report(b"bark", b"ark", &mut bytes),
        Err(io::ErrorKind::BrokenPipe)
    );
    assert!(bytes.is_empty());
}

#[test]
fn request_dispatch_uses_names_and_declared_argument_order() {
    let source = "
        fn main(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            Ok(handle choose(a, b) with First)
        }
        fn choose(a: Bytes, b: Bytes) -> Bool needs Choice {
            Choice.enabled() && Choice.pick(a, b).len() == a.len()
        }
        handler First implements Choice {
            fn pick(first: Bytes, other: Bytes) -> Bytes from { first, other } { first }
            fn enabled() -> Bool { true }
        }
        effect Choice {
            fn enabled() -> Bool;
            fn pick(x: Bytes, y: Bytes) -> Bytes from { x, y };
        }";
    let p = compile(source).unwrap();
    assert_eq!(
        p.reporter().unwrap().report(b"abc", b"d", &mut Vec::new()),
        Ok(true)
    );
    let p = compile(&source.replace("{ first }", "{ other }")).unwrap();
    assert_eq!(
        p.reporter().unwrap().report(b"abc", b"d", &mut Vec::new()),
        Ok(false)
    );
}

#[test]
fn nearest_handler_applies_only_to_the_handled_expression() {
    let p = compile(
        "
        effect Flag { fn get() -> Bool; }
        handler Yes implements Flag { fn get() -> Bool { true } }
        handler No implements Flag { fn get() -> Bool { false } }
        fn read() -> Bool needs Flag { Flag.get() }
        fn inner() -> Bool needs Flag {
            let first = handle read() with No;
            !first && read()
        }
        fn main(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            Ok(handle inner() with Yes)
        }",
    )
    .unwrap();
    assert_eq!(
        p.reporter().unwrap().report(b"", b"", &mut Vec::new()),
        Ok(true)
    );
}

#[test]
fn method_requirements_bind_in_the_installers_scope() {
    let source = "
        effect Flag { fn get() -> Bool; }
        effect Gate { fn allow() -> Bool; }
        handler Yes implements Flag { fn get() -> Bool { true } }
        handler No implements Flag { fn get() -> Bool { false } }
        handler Check implements Gate { fn allow() -> Bool needs Flag { Flag.get() } }
        fn check() -> Bool needs Gate { Gate.allow() }
        fn inner() -> Bool needs Gate { handle check() with No }
        fn install() -> Bool needs Flag { handle inner() with Check }
        fn main(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            Ok(handle install() with Yes)
        }";
    let p = compile(source).unwrap();
    assert_eq!(
        p.reporter().unwrap().report(b"", b"", &mut Vec::new()),
        Ok(true)
    );
    let bad = source.replace("install() -> Bool needs Flag", "install() -> Bool");
    let err = reject(&bad, "Check.allow requires Flag");
    assert_eq!(&bad[err.span], "Check");
}

#[test]
fn installation_cannot_hide_host_permissions() {
    let pure = MATCHER.replace(
        "Result<Bool, WriteError> needs Stdout",
        "Result<Bool, WriteError>",
    );
    let err = reject(&pure, "Terminal.line requires Stdout");
    assert_eq!(&pure[err.span], "Terminal");
    reject(
        &MATCHER.replace("needs Stdout {\n        Stdout", "{\n        Stdout"),
        "Stdout.line requires Stdout",
    );
    let allocating = MATCHER.replace(
        "needs Stdout {\n        Stdout",
        "needs Stdout, Alloc {\n        Stdout",
    );
    reject(&allocating, "Terminal.line requires Alloc");
    for name in ["Alloc", "Stdout"] {
        reject(
            &format!("handler H implements {name} {{}}"),
            "expected a user-defined effect",
        );
    }
}

#[test]
fn implementations_must_match_every_operation_exactly_once() {
    let service = "effect F { fn f(x: Bool) -> Bool; }";
    for (methods, reason) in [
        ("", "missing F.f"),
        ("fn f(b: Bytes) -> Bool { true }", "does not match F.f"),
        ("fn f(b: Bool) -> Unit {}", "does not match F.f"),
        ("fn f() -> Bool { true }", "does not match F.f"),
        ("fn g() -> Bool { true }", "no operation"),
        (
            "fn f(x: Bool) -> Bool { x } fn f(y: Bool) -> Bool { y }",
            "duplicate handler method",
        ),
        ("fn f(x: Bool) -> Bool { 0 }", "expected Bool"),
    ] {
        reject(
            &format!("{service} handler H implements F {{ {methods} }}"),
            reason,
        );
    }
    reject(
        "effect F { fn f() -> Bool; fn f() -> Bool; }",
        "duplicate operation",
    );
    reject(&format!("{service} {service}"), "duplicate declaration");
    reject("effect Alloc { fn hidden() -> Unit; }", "reserved name");
}

#[test]
fn only_an_installed_handler_discharges_a_request() {
    let service = "effect F { fn f(x: Bool) -> Bool; }
                   handler H implements F { fn f(x: Bool) -> Bool { x } }";
    for (body, reason) in [
        ("F.f(true)", "F.f requires F"),
        ("handle F.f(true) with Other", "unknown handler"),
        ("handle F.g(true) with H", "unknown operation"),
        ("handle F.f(1) with H", "expected Bool"),
        ("handle F.f() with H", "expects 1 argument, got 0"),
    ] {
        reject(&format!("{service} fn f() -> Bool {{ {body} }}"), reason);
    }
    reject(
        &format!("{service} fn main() -> Bool needs F {{ F.f(true) }}"),
        "requires a handler for F",
    );
}

#[test]
fn recursion_through_handler_installation_is_rejected() {
    reject(
        "effect E { fn ask() -> Bool; }
        handler Again implements E { fn ask() -> Bool { start() } }
        fn start() -> Bool { handle E.ask() with Again }",
        "recursive",
    );
}

#[test]
fn forwarding_reorders_services_and_skips_host_permissions() {
    let source = "
        effect Left { fn pick() -> Bool; }
        effect Right { fn pick() -> Bool; }
        handler A implements Left { fn pick() -> Bool { true } }
        handler B implements Right { fn pick() -> Bool { false } }
        fn compare() -> Bool needs Stdout, Right, Alloc, Left { Left.pick() && !Right.pick() }
        fn relay() -> Bool needs Left, Alloc, Right, Stdout { compare() }
        fn main(a: Bytes, b: Bytes) -> Result<Bool, WriteError> needs Stdout, Alloc {
            Ok(handle (handle relay() with A) with B)
        }";
    let p = compile(source).unwrap();
    assert_eq!(
        p.reporter().unwrap().report(b"", b"", &mut Vec::new()),
        Ok(true)
    );
}

#[test]
fn handlers_cannot_skip_safety_checks() {
    reject(
        "effect Pick { fn get(x: Bytes) -> u8; }
        handler Unsafe implements Pick { fn get(x: Bytes) -> u8 { x[0] } }",
        "byte index",
    );
    reject(
        "effect Flag { fn get(x: Bytes) -> Bool; }
        handler Noisy implements Flag {
            fn get(x: Bytes) -> Bool { if false { discard Stdout.line(x); } true }
        }",
        "requires Stdout",
    );
}

#[test]
fn propagate_a_handler_failure_after_the_handled_expression() {
    let source = "
        effect Save { fn write() -> Result<Unit, WriteError>; }
        handler Fail implements Save {
            fn write() -> Result<Unit, WriteError> { Err(WriteError.BrokenPipe) }
        }
        fn main(a: Bytes, b: Bytes) -> Result<Bool, WriteError> needs Stdout {
            (handle Save.write() with Fail)?;
            Stdout.line(a)?;
            Ok(true)
        }";
    let p = compile(source).unwrap();
    let mut output = Vec::new();
    assert_eq!(
        p.reporter().unwrap().report(b"abc", b"d", &mut output),
        Err(io::ErrorKind::BrokenPipe)
    );
    assert!(output.is_empty());
}

#[test]
fn a_decorator_forwards_the_same_effect_to_the_outer_handler() {
    let source = "
        effect Flag { fn get() -> Bool; }
        handler Yes implements Flag { fn get() -> Bool { true } }
        handler Invert implements Flag {
            fn get() -> Bool needs Flag { !Flag.get() }
        }
        fn main(a: Bytes, b: Bytes) -> Result<Bool, WriteError> {
            Ok(handle (handle Flag.get() with Invert) with Yes)
        }";
    let p = compile(source).unwrap();
    assert_eq!(
        p.reporter().unwrap().report(b"", b"", &mut Vec::new()),
        Ok(false)
    );
    reject(
        &source.replace(
            "handle (handle Flag.get() with Invert) with Yes",
            "handle Flag.get() with Invert",
        ),
        "Invert.get requires Flag",
    );
}

#[test]
fn an_effect_named_method_can_supply_bytes_as_an_argument() {
    compile(
        "
        effect Source { fn bytes() -> Bytes; }
        fn identity(value: Bytes) -> Bytes { value }
        fn load() -> Bytes needs Source { identity(Source.bytes()) }
    ",
    )
    .unwrap();
}
