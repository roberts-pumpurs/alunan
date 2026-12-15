use crate::diagnostic::Error;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token<'a> {
    Fixed(&'a str),
    Name(&'a str),
    Number(usize),
    Byte(u8),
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
        let (token, size) = if first.is_ascii_alphanumeric() || first == b'_' {
            let size = rest
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
            let word = &rest[..size];
            let token = match word {
                "fn" | "let" | "mut" | "return" | "discard" | "true" | "false" | "while" | "if"
                | "needs" | "loop" | "else" | "effect" | "handler" | "implements" | "handle"
                | "with" | "move" | "defer" => Token::Fixed(word),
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
            Some(".." | "->" | "==" | "!=" | "+=" | "<=" | ">=" | "&&")
        ) {
            (Token::Fixed(&rest[..2]), 2)
        } else if b"(){}[],.:;!?+-=<>&|".contains(&first) {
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
