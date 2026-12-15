use std::io::{self, BufRead};

// Only checked text reaches this operation. A continuation byte is
// the only position inside the input where a new character cannot start.
pub fn range(text: &[u8], start: usize, end: usize) -> bool {
    let boundary = |i: usize| i == text.len() || text[i] & 0xc0 != 0x80;
    start <= end && end <= text.len() && boundary(start) && boundary(end)
}

/// A final unterminated line is still a line. Preserve CR, NUL and non-UTF-8 data.
pub fn read_line(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<bool> {
    line.clear();
    if input.read_until(b'\n', line)? == 0 {
        return Ok(false);
    }
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn literals_are_borrowed_bytes_with_known_lengths() {
        let source = include_str!("../tests/programs/bytes.alu");
        let p = compile(source).unwrap();
        let mut out = Vec::new();
        assert_eq!(p.reporter().unwrap().report(b"", b"", &mut out), Ok(true));
        assert_eq!(out, b"//\0\xff\n\"\\\n");
        let err = compile(&source.replace("bytes[4]", "bytes[7]"))
            .err()
            .unwrap();
        assert!(err.message.contains("byte index"));
    }

    #[test]
    fn reject_invalid_byte_literals_at_the_literal() {
        let source = include_str!("../tests/programs/bad-escape.alu");
        for (literal, reason) in [
            (r#"b"\xF""#, "hex digits"),
            (r"b'xy'", "exactly one"),
            (r"b''", "exactly one"),
            (r"b'\q'", "unknown byte escape"),
            (r"b'é'", "non-ASCII"),
            (r#"b"unfinished"#, "unterminated"),
        ] {
            let source = source.replace(r#"b"\xF""#, literal);
            let err = compile(&source).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
            assert!(source[err.span].starts_with(literal));
        }
    }
}

#[cfg(test)]
mod text {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../tests/programs/text-literal.alu");

    #[test]
    fn utf8_views_require_explicit_conversion_and_preserve_sources() {
        let dump = compile(SOURCE).unwrap().dump(SOURCE);
        assert!(
            dump.contains("&str = \"café\"") && dump.contains("Bytes = bytes("),
            "{dump}"
        );
        for (old, new, reason) in [
            ("from text", "from other", "escape"),
            ("from text", "", "from"),
            ("bytes(text)[3]", "text[3]", "cannot index &str"),
            ("bytes(text)[3]", "bytes(text)[5]", "byte index"),
            (
                "raw(select(text, \"\"))",
                "select(text, \"\")",
                "expected Bytes, found &str",
            ),
            (
                "raw(select(text, \"\"))",
                "raw(b\"abc\")",
                "expected &str, found Bytes",
            ),
            (
                "text: &str = \"café\"",
                "text: &str = b\"abc\"",
                "expected &str",
            ),
        ] {
            let error = compile(&SOURCE.replacen(old, new, 1)).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn utf8_views_check_the_decoded_literal_including_escaped_bytes() {
        for (text, reason) in [
            (r#""a\xFF""#, "invalid UTF-8"),
            (r#""\xC3""#, "incomplete UTF-8"),
            (r#""\xED\xA0\x80""#, "invalid UTF-8"),
            (r#""\xC0\x80""#, "invalid UTF-8"),
            (r#""\q""#, "unknown text escape"),
            (r#""\xA""#, "hex digits"),
        ] {
            let src = format!("fn value() -> &str {{ {text} }}");
            let error = compile(&src).err().unwrap();
            assert_eq!(&src[error.span.clone()], text);
            assert!(error.message.contains(reason), "{error:?}");
        }
    }
}

#[cfg(test)]
mod validation {
    use crate::compiler::compile;
    const BAD: &str = include_str!("../tests/programs/utf8-refill.alu");
    const VALIDATE: &str = include_str!("../tests/programs/utf8.alu");

    fn invalid(text: &str, reason: &str) {
        let error = compile(text)
            .err()
            .unwrap_or_else(|| panic!("accepted {text}"));
        assert!(
            error.message.contains(reason),
            "{error:?} expected {reason}"
        );
    }

    #[test]
    fn utf8_views_follow_the_original_range_through_results_and_question_marks() {
        invalid(BAD, "borrowed bytes");
        compile(&BAD.replace("0..5", "0..3")).unwrap();
        let checked = BAD.replace("utf8(", "validate(");
        let helper = VALIDATE.split("fn report").next().unwrap();
        invalid(&format!("{helper}{checked}"), "borrowed bytes");
        let refill = BAD
            .replace("needs Stdout", "needs Stdout, Stdin")
            .replace("buffer[3] = b'\\xFF';", "discard Stdin.read(&mut buffer);");
        invalid(&refill, "borrowed bytes");
        let consumed = BAD.replace("    buffer[3] = b'\\xFF';\n", "").replace(
            "Ok(Stdout.line(bytes(text))?)",
            "Stdout.line(bytes(text))?; buffer[3] = b'\\xFF'; Ok(())",
        );
        compile(&consumed).unwrap();
    }

    #[test]
    fn utf8_views_keep_the_source_live_through_a_moved_or_borrowed_match() {
        let source = r#"fn show() -> Unit needs Stdout {
            let mut input = [b'a'; 3];
            let checked = utf8(&input[0..3]);
            let text = match move checked { Ok(s) => s, Err(_: Utf8Error) => "" };
            input[1] = 0u8;
            discard Stdout.line(bytes(text));
        }"#;
        for prefix in ["move checked", "&checked"] {
            let program = source.replace("move checked", prefix);
            invalid(&program, "borrowed bytes");
            compile(&program.replace("input[1] = 0u8;", "")).unwrap();
        }
        let stale = source
            .replace("input[1] = 0u8;", "")
            .replace("let text =", "input[1] = 0u8; let text =");
        invalid(&stale, "borrowed bytes");
    }

    #[test]
    fn utf8_views_cannot_escape_a_stack_array_or_a_freed_buffer() {
        invalid(
            "fn leak() -> Result<&str, Utf8Error> {let a = [0u8; 3]; utf8(&a[0..3])}",
            "escape",
        );
        invalid(
            "fn leak() -> Result<&str, Utf8Error> {let a = [0u8; 3]; Ok(utf8(&a[0..3])?)}",
            "escape",
        );
        invalid(
            "fn mix(a: Bytes,b:Bytes) -> Result<&str,Utf8Error> from a { utf8(b) }",
            "escape",
        );
        invalid("fn leak<A>(data: Buffer<A>, alloc: &mut Allocator<A>) -> Result<&str,Utf8Error> needs Free<A> {
             defer Buffer.free(move data,alloc);
             utf8(data.bytes())
        }","escape");
        let from = "fn borrow(a: Bytes, b: Bytes) -> Result<&str, Utf8Error> from a { utf8(a) }
            fn test() -> Result<Unit, Utf8Error | WriteError> needs Stdout {
                let mut a = [b'x'; 2]; let mut b = [b'y'; 2];
                let s = borrow(&a[0..2], &b[0..2])?;
                b[0] = 0u8;
                Ok(Stdout.line(bytes(s))?)
            }";
        compile(from).unwrap();
        invalid(&from.replace("b[0] = 0", "a[0] = 0"), "borrowed bytes");
    }

    #[test]
    fn utf8_views_preserve_success_length_without_assuming_the_input_is_valid() {
        let source = r#"fn get() -> Result<u8,Utf8Error> {
              let text = utf8(b"caf\xC3\xA9")?;
              Ok(bytes(text)[4])
        }"#;
        compile(source).unwrap();
        invalid(&source.replace("[4]", "[5]"), "byte index");
        invalid(
            r#"fn bad() -> u8 {
            match utf8(b"\xFF") { Ok(_) => 0u8, Err(_: Utf8Error) => b""[0] }
        }"#,
            "byte index",
        );
    }
}

#[cfg(test)]
mod ranges {
    use crate::compiler::compile;

    #[test]
    fn text_search_checks_every_offset_in_mixed_width_text() {
        let sample = "x\0éλ界🌊e\u{301}";
        let offsets = (0..=sample.len() + 2).chain([usize::MAX]);
        for a in offsets.clone() {
            for b in offsets.clone() {
                assert_eq!(
                    super::range(sample.as_bytes(), a, b),
                    sample.get(a..b).is_some(),
                    "{a}..{b}"
                );
            }
        }
    }

    #[test]
    fn text_search_requires_both_cases_and_a_live_source() {
        let src = include_str!("../tests/programs/text-search.alu");
        compile(src).unwrap();
        for (old, new, reason) in [
            (
                "Some(_) => 1, None => 0",
                "None => 0",
                "missing match arm for Some",
            ),
            (
                "Some(_) => 1, None => 0",
                "Some(_) => 1",
                "missing match arm for None",
            ),
            (
                "Some(_) => 1, None => 0",
                "None => 0, None => 1",
                "duplicate Option",
            ),
            (
                "Some(_) => 1, None => 0",
                "Ok(_) => 1, None => 0",
                "Some(value) or None",
            ),
            (
                "match move b",
                "discard move b; match move b",
                "moved Option",
            ),
            ("from source", "from pattern", "escape"),
            (
                "findText(source, pattern)",
                "findText(source, bytes(pattern))",
                "expected &str",
            ),
            (
                "Some(&line[0..1])",
                "Some(\"bad\")",
                "expected Option<Bytes>",
            ),
        ] {
            let error = compile(&src.replace(old, new)).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
        let wrong = include_str!("../tests/programs/text-search-refill.alu");
        let err = compile(wrong).err().unwrap();
        assert!(err.message.contains("borrowed bytes"));
        assert_eq!(&wrong[err.span], "source.clear()");
    }

    #[test]
    fn text_search_retains_length_only_for_a_successful_match() {
        for (expr, i) in [
            ("sliceText(\"café\",3,5)", 1),
            ("findText(\"café\",\"é\")", 1),
        ] {
            let src = |i| {
                format!(
                    "fn last() -> u8 {{ match {expr} {{ Some(s) => bytes(s)[{i}], None => 0u8 }} }}"
                )
            };
            compile(&src(i)).unwrap();
            assert!(
                compile(&src(i + 1))
                    .err()
                    .unwrap()
                    .message
                    .contains("byte index")
            );
        }
        let stale = "fn stale() -> Option<Bytes> { let local = [0u8; 2]; Some(&local[0..2]) }";
        assert!(compile(stale).err().unwrap().message.contains("escape"));
    }
}
