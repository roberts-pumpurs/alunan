use crate::diagnostic::Error;

#[derive(Clone, Debug, PartialEq)]
pub enum Token<'a> {
    Fixed(&'a str),
    Name(&'a str),
    Number(usize),
    Byte(u8),
    Bytes(Vec<u8>),
}

pub type Spanned<'a> = (usize, Token<'a>, usize);

pub fn lex<'a>(source: &'a str, errors: &mut Vec<Error>) -> Vec<Spanned<'a>> {
    let mut tokens = Vec::new();
    let mut rest = source;
    while let Some(&first) = rest.as_bytes().first() {
        let start = source.len() - rest.len();
        if first.is_ascii_whitespace() {
            rest = &rest[1..];
            continue;
        }
        if rest.starts_with("//") {
            rest = rest.split_once('\n').map_or("", |(_, after)| after);
            continue;
        }
        if rest.starts_with("b\"") || rest.starts_with("b'") {
            let (token, size) = literal(rest);
            match token {
                Ok(token) => tokens.push((start, token, start + size)),
                Err(message) => {
                    errors.push(Error::new(start..start + size, message));
                    // Recover as an expression so the next delimiter still belongs to this statement.
                    tokens.push((start, Token::Byte(0), start + size));
                }
            }
            rest = &rest[size..];
            continue;
        }
        let (token, size) = if first.is_ascii_alphanumeric() || first == b'_' {
            let size = rest
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
            let word = &rest[..size];
            let token = match word {
                "CatchPanic" | "Catch" | "enum" | "fn" | "let" | "mut" | "return" | "discard"
                | "true" | "false" | "while" | "if" | "needs" | "loop" | "else" | "effect"
                | "handler" | "implements" | "handle" | "errdefer" | "copy" | "attempt"
                | "from" | "match" | "type" | "break" | "with" | "move" | "defer" => {
                    Token::Fixed(word)
                }
                _ if first.is_ascii_digit() && word.ends_with("u8") => {
                    match word[..size - 2].parse() {
                        Ok(n) => Token::Byte(n),
                        Err(_) => {
                            errors.push(Error::new(
                                start..start + size,
                                "expected a decimal byte in 0..=255",
                            ));
                            rest = &rest[size..];
                            continue;
                        }
                    }
                }
                _ if first.is_ascii_digit() => match word.parse() {
                    Ok(n) => Token::Number(n),
                    Err(_) => {
                        errors.push(Error::new(
                            start..start + size,
                            "expected a decimal usize that fits the target",
                        ));
                        rest = &rest[size..];
                        continue;
                    }
                },
                _ => Token::Name(word),
            };
            (token, size)
        } else if matches!(
            rest.get(..2),
            Some("=>" | ".." | "->" | "==" | "!=" | "+=" | "<=" | ">=" | "&&" | "||")
        ) {
            (Token::Fixed(&rest[..2]), 2)
        } else if b"(){}[],.:;!?+-=<>&|*".contains(&first) {
            (Token::Fixed(&rest[..1]), 1)
        } else {
            let c = rest.chars().next().unwrap();
            errors.push(Error::new(
                start..start + c.len_utf8(),
                format!("unsupported character `{c}`"),
            ));
            rest = &rest[c.len_utf8()..];
            continue;
        };
        tokens.push((start, token, start + size));
        rest = &rest[size..];
    }
    tokens
}

// Keep the closing quote in the token span even when an escape is invalid.
fn literal(rest: &str) -> (Result<Token<'_>, &'static str>, usize) {
    let quote = rest.as_bytes()[1];
    let mut escaped = false;
    for (offset, ch) in rest[2..].char_indices() {
        let i = offset + 2;
        if matches!(ch, '\n' | '\r') {
            return (Err("unterminated byte literal"), i);
        }
        if !escaped && ch as u32 == quote as u32 {
            let token = decode(&rest[2..i]).and_then(|bytes| match (quote, bytes.as_slice()) {
                (b'"', _) => Ok(Token::Bytes(bytes)),
                (_, [byte]) => Ok(Token::Byte(*byte)),
                _ => Err("expected exactly one byte"),
            });
            return (token, i + 1);
        }
        escaped = !escaped && ch == '\\';
    }
    (Err("unterminated byte literal"), rest.len())
}

fn decode(text: &str) -> Result<Vec<u8>, &'static str> {
    let mut bytes = text.bytes();
    let mut out = Vec::new();
    while let Some(c) = bytes.next() {
        out.push(match c {
            b'\\' => match bytes.next() {
                Some(b'n') => b'\n',
                Some(b'r') => b'\r',
                Some(b't') => b'\t',
                Some(b'0') => 0,
                Some(c @ (b'\'' | b'"' | b'\\')) => c,
                Some(b'x') => {
                    let mut digit = || {
                        bytes
                            .next()
                            .and_then(|b| (b as char).to_digit(16))
                            .map(|n| n as u8)
                            .ok_or("expected two hex digits after \\x")
                    };
                    digit()? * 16 + digit()?
                }
                _ => return Err("unknown byte escape"),
            },
            c if c.is_ascii() => c,
            _ => return Err("use \\xNN for non-ASCII bytes"),
        });
    }
    Ok(out)
}
