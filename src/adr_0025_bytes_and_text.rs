use std::io::{self, BufRead};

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
