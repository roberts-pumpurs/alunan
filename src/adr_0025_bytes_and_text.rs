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
