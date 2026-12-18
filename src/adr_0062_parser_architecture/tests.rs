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
fn trailing_effect_comma_points_before_the_body() {
    for body in ["0", "value", "let x = 1; x", ""] {
        let header = "fn f() -> Int needs Stderr, Free<A>";
        let source = format!("{header}, // keep this\n {{ {body} }}");
        let Err(err) = parse(&source) else {
            panic!("accepted a trailing effect comma")
        };
        assert_eq!(err.span, header.len()..header.len() + 1);
        assert_eq!(
            err.message,
            "remove the trailing comma after the last effect in `needs`"
        );
        parse(&source.replacen(">,", ">", 1)).unwrap();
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

#[test]
fn if_let_reports_the_bad_input_guard_or_binding_at_its_source() {
    for (condition, site, reason) in [
        ("let Ok(i) = lookup()", "lookup()", "name the result"),
        ("let Ok(i) = r", "r", "&name"),
        ("let Ok(i) = move r", "move r", "match move"),
        ("let Ok(i) = &mut r", "&mut r", "match &mut"),
        ("let Ok(i) = &p", "&p", "shared Result"),
        ("let Some(i) = &r", "Some(i)", "expected Ok"),
        ("let Ok(p) = &r", "Ok(p)", "shadows"),
        ("let Ok(i) = &r && i", "i", "expected Bool"),
        ("let Ok(i) = &r || p", "||", "skip the pattern"),
        ("let Ok(i) = &r && p || p", "||", "skip the pattern"),
        ("p && let Ok(i) = &r", "let", "nested test"),
        ("!let Ok(i) = &r", "let", "nested test"),
        ("let Ok(i) = &r && let Err(_) = &r", "let", "nested test"),
        (
            "let Ok(i) = &r && false && Probe.ready()",
            "Probe.ready()",
            "requires Probe",
        ),
    ] {
        let source = format!(
            "effect Probe {{ fn ready() -> Bool; }}
            fn f(r: Result<usize, Overflow>, p: Bool) -> Int {{
                if {condition} {{ 1 }} else {{ 2 }}
            }}"
        );
        let err = compile(&source).err().expect(condition);
        assert!(err.message.contains(reason), "{condition}: {err:?}");
        assert_eq!(&source[err.span.clone()], site, "{err:?}");
        assert_eq!(err.span.start, source.rfind(site).unwrap(), "{condition}");
    }
}

#[test]
fn if_let_names_and_bounds_belong_only_to_the_successful_path() {
    for tail in [
        "else if i == 0 { return 2; } 3",
        "else { discard i; } 3",
        "discard i; 3",
    ] {
        let source = format!(
            "fn f(r: Result<usize, Overflow>) -> Int {{
            if let Ok(i) = &r && i > 0 {{ return 1; }} {tail}
        }}"
        );
        let err = compile(&source).err().expect(tail);
        assert_eq!(&source[err.span], "i");
        assert!(err.message.contains("unknown variable"));
    }
    let source = "fn read(data: Bytes, r: Result<usize, Overflow>) -> u8 {
        if let Ok(i) = &r && i < data.len() && data[i] == 1u8 { data[i] }
        else if let Ok(i) = &r && i < data.len() { data[i] }
        else { 0u8 }
    }";
    compile(source).unwrap();
    let bad = source.replace("&& i < data.len() {", "{");
    let err = compile(&bad).err().unwrap();
    assert_eq!(err.span.start, bad.rfind("data[i]").unwrap());
    assert!(err.message.contains("cannot prove the byte index"));
}

#[test]
fn if_let_keeps_guard_moves_and_invalidates_bounds_after_a_write() {
    let source = "fn f(r: Result<usize, Overflow>) -> Int {
        if let Ok(i) = &r && i == 0 { discard move r; return 1; }
        else if let Err(_) = &r { discard move r; return 2; }
        discard move r;
        0
    }";
    compile(source).unwrap();
    let bad = source.replace(
        "i == 0 { discard move r;",
        "-> Bool { discard move r; false } {",
    );
    let err = compile(&bad).err().unwrap();
    assert_eq!(&bad[err.span.clone()], "Err(_)");
    assert_eq!(&bad[err.labels()[0].0.clone()], "move r");
    assert!(err.message.contains("moved result"));

    let stale = "fn read(r: Result<usize, Overflow>, data: Bytes) -> u8 {
        let mut i = 0;
        if let Ok(n) = &r && i < data.len() && -> Bool { i = n; true } {
            data[i]
        } else { 0u8 }
    }";
    let err = compile(stale).err().unwrap();
    assert_eq!(&stale[err.span], "data[i]");
    assert!(err.message.contains("cannot prove the byte index"));
}

#[test]
fn if_let_ends_a_buffer_loan_on_guard_failure_or_last_use() {
    let source = include_str!("../../tests/programs/borrow-result-stale.alu");
    let (start, rest) = source.split_once("let view = match").unwrap();
    let (_, end) = rest.split_once("match move result").unwrap();
    let clear = "match &mut result { Ok(inner) => inner.clear(), Err(_) => (), };";
    let read = "discard Stdout.line(data.bytes());";
    let program = |body: &str, owner: &str| format!("{start}{body} match move {owner}{end}");
    let test = "if let Ok(data) = &result && data.len() > 0";
    let valid = format!("{test} {{ {read} {clear} }} else {{ {clear} }}");
    compile(&program(&valid, "result")).unwrap();
    let view = format!("let view = {test} {{ data.bytes() }} else {{ b\"\" }};");
    for (body, owner, site, later) in [
        (
            format!("{test} {{ {clear} {read} }}"),
            "result",
            "&mut result",
            "data.bytes()",
        ),
        (
            format!("{view} {clear} discard Stdout.line(view);"),
            "result",
            "&mut result",
            "Stdout.line(view)",
        ),
        (
            format!("{view} let moved = move result; discard Stdout.line(view);"),
            "moved",
            "move result",
            "Stdout.line(view)",
        ),
    ] {
        let source = program(&body, owner);
        let err = compile(&source).err().expect(&body);
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
        assert_eq!(&source[err.span.clone()], site);
        assert_eq!(&source[err.labels()[0].0.clone()], later);
    }
}

#[test]
fn if_let_reading_a_scalar_field_still_needs_the_borrowed_record() {
    let source = "struct Entry { count: usize }
        fn read() -> usize {
            let mut result: Result<Entry, Overflow> = Ok(Entry { count: 7 });
            if let Ok(entry) = &result {
                let saved = entry.count;
                match &mut result { Ok(other) => { other.count = 8; }, Err(_) => (), };
                return saved;
            }
            0
        }";
    compile(source).unwrap();
    let bad = source.replace("return saved", "return entry.count");
    let err = compile(&bad).err().unwrap();
    assert_eq!(&bad[err.span.clone()], "&mut result");
    assert_eq!(err.labels()[0].0.start, bad.rfind("entry.count").unwrap());
    assert!(err.message.contains("conflicting borrow"), "{err:?}");
}

#[test]
fn if_let_option_requires_a_shared_name_and_scopes_the_payload_to_success() {
    for (statement, reason) in [
        ("if let Some(x) = move opt {}", "match move"),
        ("if let Some(x) = &mut opt {}", "match &mut"),
        ("if let Some(x) = Some(0u8) {}", "name the result"),
        ("if let Ok(x) = &opt {}", "expected Some"),
        ("if let Some(x: u8) = &opt {}", "expected Some"),
        ("if let Some(opt) = &opt {}", "shadows"),
        ("let Some(x) = move opt;", "expected `else`"),
        ("let Some(x) = move opt else {};", "must diverge"),
    ] {
        let source = format!("fn f(opt: Option<u8>) -> Int {{ {statement} 0 }}");
        let err = compile(&source).err().expect(statement);
        assert!(err.message.contains(reason), "{statement}: {err:?}");
    }
    for tail in [
        "else if x == 0u8 { return 2; }",
        "else { discard x; }",
        "discard x;",
    ] {
        let source = format!(
            "fn f(opt: Option<u8>) -> Int {{
                if let Some(x) = &opt && x == 1u8 {{ return 1; }} {tail} 0
            }}"
        );
        let err = compile(&source).err().expect(tail);
        assert_eq!(&source[err.span], "x");
        assert!(err.message.contains("unknown variable"));
    }
}

#[test]
fn if_let_option_keeps_the_source_live_through_the_last_view_use() {
    let program = |body: &str| {
        format!(
            "fn f() -> Unit {{
            let mut buf = [1u8; 3];
            let hit = Some(&buf[0..3]);
            {body}
        }}"
        )
    };
    let test = "if let Some(data) = &hit && data.len() > 0";
    let write = "buf[0] = 2u8;";
    let read = "discard data[0];";
    compile(&program(&format!(
        "{test} {{ {read} {write} }} else {{ {write} }}"
    )))
    .unwrap();
    for body in [
        format!("{write} {test} {{ {read} }}"),
        format!("{test} {{ {write} {read} }}"),
        format!(r#"let view = {test} {{ data }} else {{ b"" }}; {write} discard view.len();"#),
    ] {
        let source = program(&body);
        let err = compile(&source).err().expect(&body);
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
        assert_eq!(&source[err.span], "buf[0]");
    }
}
