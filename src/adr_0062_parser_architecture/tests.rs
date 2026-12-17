use super::{Declaration, parse, recover};
use crate::compiler::compile;

#[test]
fn a_semicolon_ends_a_statement_without_discarding_its_value() {
    compile("fn f() -> Bool { let x = true; x }").unwrap();
    compile("fn f() -> Bool { return true; }").unwrap();
    compile("fn f() -> Unit { discard true; }").unwrap();
    let Err(err) = compile("fn f() -> Bool { true; }") else {
        panic!("silently returned or discarded a terminated expression")
    };
    assert!(err.message.contains("unused Bool"));
}

#[test]
fn line_breaks_do_not_terminate_statements() {
    compile(
        "effect Output { fn line(bytes: Bytes) -> Result<Unit, WriteError>; }
        fn f(b: Bytes) -> Result<Bool, WriteError> needs Output {
        Output.line(
            b
        )
        ?; Ok(true)
    }",
    )
    .unwrap();
    for body in [
        "let x = true\nx",
        "return true",
        "discard true",
        "let mut n = 0; n += 1",
        "f()\ntrue",
    ] {
        let source = format!("fn f() -> Bool {{ {body} }}");
        let Err(err) = parse(&source) else {
            panic!("missed separator in {body}")
        };
        assert!(err.message.contains("expected `;`"), "{body}: {err:?}");
    }
}

#[test]
fn recover_at_each_semicolon_then_read_the_next_function() {
    let source = "fn f() -> Bool { let a = ; let b = ; false } fn g() -> Bool { true }";
    let (functions, errors) = recover(source);
    assert_eq!(functions.len(), 2);
    assert!(matches!(&functions[1], Declaration::Function(f) if f.header.name == "g"));
    assert_eq!(errors.len(), 2);
    for (err, (offset, _)) in errors.iter().zip(source.match_indices(';')) {
        assert_eq!(err.span, offset..offset + 1);
        assert!(err.message.contains("expression"));
    }
    assert!(compile(source).is_err());
}

#[test]
fn recover_after_an_unknown_character_or_missing_brace() {
    for (bad, expected) in [
        ("fn f() -> Bool { true ☃ }", "unsupported character"),
        ("fn f() -> Bool { true", "expected `}`"),
    ] {
        let source = format!("{bad}\nfn g() -> Bool {{ true }}");
        let (functions, errors) = recover(&source);
        assert!(matches!(functions.last(), Some(Declaration::Function(f)) if f.header.name == "g"));
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains(expected));
        if bad.contains('☃') {
            assert_eq!(&source[errors[0].span.clone()], "☃");
        }
        assert!(compile(&source).is_err());
    }
}

#[test]
fn effect_names_are_resolved_after_parsing() {
    let source = "fn f() -> Unit needs Diagnostics {}";
    parse(source).unwrap();
    let Err(err) = compile(source) else {
        panic!("unknown effect accepted")
    };
    assert_eq!(&source[err.span], "Diagnostics");
    assert!(err.message.contains("unsupported effect"));
}

#[test]
fn missing_semicolon_points_before_the_trailing_comment() {
    let source = "fn f() -> Bool { let x = true // keep this\n x }";
    let Err(err) = parse(source) else {
        panic!("missed semicolon")
    };
    let end = source.find(" //").unwrap();
    assert_eq!(err.span, end..end);
    assert!(err.message.contains("expected `;`"));
}

#[test]
fn match_block_recovers_at_a_semicolon_in_each_arm() {
    let source = "fn f(b: Bool) -> Bool { match b {
        true => { let x = ; false },
        false => { let y = ; true },
    } } fn after() -> Unit {}";
    let (declarations, errors) = recover(source);
    assert_eq!(declarations.len(), 2);
    assert!(matches!(&declarations[1], Declaration::Function(f) if f.header.name == "after"));
    assert_eq!(errors.len(), 2);
    for (error, (offset, _)) in errors.iter().zip(source.match_indices(';')) {
        assert_eq!(error.span, offset..offset + 1);
    }
}

#[test]
fn else_if_can_use_only_the_bounds_proved_on_every_incoming_path() {
    let source = "fn read(data: Bytes, i: usize, skip: Bool) -> u8 {
        if i >= data.len() { 0u8 }
        else if !skip { data[i] }
        else { 1u8 }
    }";
    compile(source).unwrap();
    let weakened = source.replace("i >= data.len()", "i >= data.len() && skip");
    let error = compile(&weakened).err().unwrap();
    assert_eq!(&weakened[error.span], "data[i]");
    assert!(error.message.contains("cannot prove the byte index"));
}

#[test]
fn else_if_reports_the_bad_test_or_value_at_its_source() {
    for (body, site, reason) in [
        (
            "if p { 1 } else if 42 { 2 } else { 3 }",
            "42",
            "expected Bool",
        ),
        (
            "let n: Int = if p { 1 } else if !p { false } else { 3 }; n",
            "false",
            "expected Int",
        ),
        (
            "let n = if p { 1 } else if !p { 2 } else { false }; 0",
            "false",
            "expected usize, found Bool",
        ),
        ("if p {} else if !p { true } 0", "true", "unused Bool"),
        ("if p {} else loop {} 0", "loop", "expected `{` or `if`"),
    ] {
        let source = format!("fn f(p: Bool) -> Int {{ {body} }}");
        let error = compile(&source).err().unwrap();
        assert_eq!(&source[error.span.clone()], site, "{error:?}");
        assert!(error.message.contains(reason), "{error:?}");
    }
}

#[test]
fn else_if_checks_the_effect_even_when_the_first_test_succeeds() {
    let source = "effect Probe { fn ready() -> Bool; }
        fn f() -> Int { if true { 1 } else if Probe.ready() { 2 } else { 3 } }";
    let error = compile(source).err().unwrap();
    assert_eq!(&source[error.span], "Probe.ready()");
    assert!(error.message.contains("requires Probe"));
}

#[test]
fn else_if_requires_a_final_else_only_for_a_value() {
    compile("fn f(p: Bool) -> Int { if p { return 1; } else if !p { return 2; } 3 }").unwrap();
    for body in [
        "if p { 1 } else if !p { 2 }",
        "let n: Int = if p { 1 } else if !p { 2 } // missing\n; n",
    ] {
        let source = format!("fn f(p: Bool) -> Int {{ {body} }}");
        let at = source.find("{ 2 }").unwrap() + "{ 2 }".len();
        let error = compile(&source).err().unwrap();
        assert_eq!(error.span, at..at, "{error:?}");
        assert!(error.message.contains("expected `else`"), "{error:?}");
    }
}
