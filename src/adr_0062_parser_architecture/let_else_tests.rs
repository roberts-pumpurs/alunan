use crate::compiler::compile;

#[test]
fn failure_must_leave_even_when_the_payload_is_unused() {
    for body in [
        "false",
        "if strict { return Ok(false); }",
        "loop { break; }",
        "report()?;",
    ] {
        let source = format!(
            r#"fn report() -> Result<Unit, BoundsError> {{ Ok(()) }}
            fn read(strict: Bool) -> Result<Bool, BoundsError> {{
                let Ok(byte) = getByte(b"", 0) else {{ {body} }};
                Ok(true)
            }}"#
        );
        let err = compile(&source).err().unwrap();
        assert!(err.message.contains("must diverge"), "{err:?}");
        assert_eq!(&source[err.span.clone()], body.trim_end_matches(';'));
        assert_eq!(&source[err.labels()[0].0.clone()], "Ok(byte)");
    }
}

#[test]
fn a_break_must_target_an_enclosing_loop_and_never_calls_must_be_checked() {
    compile(
        r#"fn read(strict: Bool) -> Bool {
        loop {
            let Some(text) = findText("a", "b") else {
                if strict { return false; } else { break; }
            };
            return bytes(text).len() > 0;
        }
        true
    }"#,
    )
    .unwrap();
    let source = include_str!("../../tests/programs/never.alu").replace(
        "if background { pump(); }",
        r#"let Some(hit) = findText("a", "a") else { pump(); };"#,
    );
    compile(&source).unwrap();
    let missing = source.replace("needs Events, Stall", "needs Stall");
    let err = compile(&missing).err().unwrap();
    assert_eq!(&missing[err.span], "pump()");
}

#[test]
fn binding_and_initializer_diagnostics_keep_their_source_spans() {
    for (stmt, site, reason) in [
        ("let Ok(x) = r else { return 1; };", "r", "move name"),
        ("let Ok(x) = &r else { return 1; };", "&r", "move name"),
        (
            "let Ok(x) = (getByte(b\"\", 0)?) else { return 1; };",
            "?",
            "forwards",
        ),
        (
            "let Ok(x): usize = move r else { return 1; };",
            "usize",
            "expected usize",
        ),
        (
            "let Some(x) = move r else { return 1; };",
            "Some(x)",
            "Option",
        ),
        ("let Ok(r) = move r else { return 1; };", "Ok(r)", "shadows"),
        (
            "let Ok(x) = move x else { return 1; };",
            "move x",
            "unknown variable",
        ),
        (
            "let Ok(x) = move r else { discard x; return 1; };",
            "x",
            "unknown variable",
        ),
        (
            "let Ok(_) = move r else { return 1; };",
            "Ok(_)",
            "immutable name",
        ),
        (
            "let Ok(x: u8) = move r else { return 1; };",
            "Ok(x: u8)",
            "use match",
        ),
        (
            "let Err(x) = move r else { return 1; };",
            "Err(x)",
            "use match",
        ),
        (
            "let Ok(Some(x)) = move r else { return 1; };",
            "Some(x)",
            "use match",
        ),
        (
            "let Ok(x) | Err(x) = move r else { return 1; };",
            "Ok(x)",
            "use match",
        ),
        (
            "let Ok(mut x) = move r else { return 1; };",
            "mut x",
            "immutable name",
        ),
        ("let x = move r else { return 1; };", "else", "plain let"),
    ] {
        let source = format!("fn f(r: Result<u8, BoundsError>) -> Int {{ {stmt} 0 }}");
        let err = compile(&source).err().expect(stmt);
        assert_eq!(&source[err.span.clone()], site, "{stmt}: {err:?}");
        assert!(err.message.contains(reason), "{stmt}: {err:?}");
    }
    for (declaration, token) in [
        ("let Ok(x) = move r", "else"),
        ("let Ok(x) = move r else { return 1; }", ";"),
    ] {
        let before = format!("fn f(r: Result<u8, BoundsError>) -> Int {{ {declaration}");
        let source = format!(
            "{before} // end\n {} 0 }}",
            if token == "else" { ";" } else { "" }
        );
        let err = compile(&source).err().unwrap();
        assert_eq!(err.span, before.len()..before.len());
        assert!(err.message.contains(token), "{err:?}");
    }
}

#[test]
fn both_paths_consume_the_input() {
    for body in [
        "{ discard move r; return 1; };",
        "{ return 1; }; discard move r;",
    ] {
        let source = format!(
            "fn f(r: Result<u8, BoundsError>) -> Int {{ let Ok(x) = move r else {body} 0 }}"
        );
        let err = compile(&source).err().unwrap();
        assert!(err.message.contains("moved result"), "{err:?}");
        assert_eq!(err.span.start, source.rfind("move r").unwrap());
        assert_eq!(err.labels()[0].0.start, source.find("move r").unwrap());
    }
}

#[test]
fn the_omitted_error_cannot_abandon_a_retry_handle() {
    let source = include_str!("../../tests/programs/pending-close.alu").replace(
        "let mut outcome = forward(Database.close(move db));",
        "let Ok(done) = Database.close(move db) else { return 1; };",
    );
    let err = compile(&source).err().unwrap();
    assert_eq!(&source[err.span.clone()], "Ok(done)");
    assert!(
        err.message.contains("PendingClose") && err.message.contains("Err((pending, reason))"),
        "{err:?}"
    );
}

#[test]
fn moving_an_option_keeps_the_loan_until_the_last_payload_use() {
    let source = include_str!("../../tests/programs/text-search-refill.alu");
    let (before, rest) = source.split_once("source.clear();").unwrap();
    let (_, after) = rest.split_once("\n}").unwrap();
    let good = format!(
        "{before}let Some(text) = move hit else {{ return Ok(()); }};
        Stdout.line(bytes(text))?;
        source.clear();
        Ok(())
    }}{after}"
    );
    compile(&good).unwrap();
    let early = good.replace("Stdout.line", "source.clear(); Stdout.line");
    let err = compile(&early).err().unwrap();
    assert_eq!(&early[err.span], "source.clear()");
    assert!(err.message.contains("invalidate borrowed bytes"));
}
