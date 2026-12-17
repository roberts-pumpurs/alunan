use crate::{adr_0021_typed_remainders::Selection, diagnostic::Error};

#[derive(Clone, Debug, PartialEq)]
pub enum Token<'a> {
    Fixed(&'a str),
    TypeOpen,
    Restrictions(Vec<String>),
    CallOpen,
    Constructor(&'a str),
    FieldSelector(Selection),
    Name(&'a str),
    Lifetime(&'a str),
    Number(usize),
    Float(f64),
    U32(u32),
    U64(usize),
    I64(i64),
    MinMagnitude,
    Byte(u8),
    Bytes(Vec<u8>),
    Text(String),
}

pub type Spanned<'a> = (usize, Token<'a>, usize);

pub(super) fn name<'a>(token: &Token<'a>) -> Option<&'a str> {
    match token {
        Token::Name(word)
        | Token::Fixed(word @ ("only" | "without" | "as" | "allocator" | "grant")) => Some(word),
        _ => None,
    }
}

fn integer(word: &str) -> Result<Token<'_>, &'static str> {
    let (digits, radix) = match word.strip_prefix("0x") {
        Some(hex) => (hex, 16),
        None => (word, 10),
    };
    if let Some(n) = digits.strip_suffix("u8") {
        u8::from_str_radix(n, radix)
            .map(Token::Byte)
            .map_err(|_| "expected a byte in 0..=255")
    } else if let Some(n) = digits.strip_suffix("u32") {
        u32::from_str_radix(n, radix)
            .map(Token::U32)
            .map_err(|_| "literal does not fit u32")
    } else if let Some(n) = digits.strip_suffix("i64") {
        match u64::from_str_radix(n, radix) {
            Ok(n) if n == i64::MIN.unsigned_abs() => Ok(Token::MinMagnitude),
            Ok(n) if n <= i64::MAX as u64 => Ok(Token::I64(n as i64)),
            _ => Err("literal does not fit i64"),
        }
    } else if let Some(n) = digits.strip_suffix("u64") {
        usize::from_str_radix(n, radix)
            .map(Token::U64)
            .map_err(|_| "literal does not fit u64")
    } else {
        usize::from_str_radix(digits, radix)
            .map(Token::Number)
            .map_err(|_| "expected a usize that fits the target")
    }
}

// Only a digit after the dot starts a fraction. Leave ranges and
// member access to their own tokens.
fn float_length(bytes: &[u8]) -> Option<usize> {
    let digits = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit()).count();
    let mut i = digits(bytes);
    let fraction = bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
    if fraction {
        i += 1 + digits(&bytes[i + 1..]);
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        return Some(i + digits(&bytes[i..]));
    }
    fraction.then_some(i)
}

pub(crate) fn tokens<'a>(source: &'a str, errors: &mut Vec<Error>) -> Vec<Spanned<'a>> {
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
        if first == b'"' || rest.starts_with("b\"") || rest.starts_with("b'") {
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
        if first.is_ascii_digit()
            && let Some(size) = float_length(rest.as_bytes())
        {
            match rest[..size].parse::<f64>() {
                Ok(n) if n.is_finite() => tokens.push((start, Token::Float(n), start + size)),
                _ => {
                    errors.push(Error::new(
                        start..start + size,
                        "expected a finite Float literal",
                    ));
                    tokens.push((start, Token::Float(0.0), start + size));
                }
            }
            rest = &rest[size..];
            continue;
        }
        let (token, size) = if first == b'\''
            && rest
                .as_bytes()
                .get(1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        {
            let size = 1 + rest[1..]
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
            (Token::Lifetime(&rest[..size]), size)
        } else if first.is_ascii_alphanumeric() || first == b'_' {
            let size = rest
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
            let word = &rest[..size];
            let token = match word {
                "import" | "pub" | "trait" | "impl" | "for" | "CatchPanic" | "Catch" | "struct"
                | "enum" | "fn" | "let" | "mut" | "return" | "discard" | "true" | "false"
                | "comptime" | "while" | "if" | "needs" | "loop" | "else" | "effect"
                | "handler" | "implements" | "handle" | "errdefer" | "copy" | "attempt"
                | "from" | "match" | "type" | "break" | "with" | "move" | "defer" => {
                    Token::Fixed(word)
                }
                _ if first.is_ascii_digit() => match integer(word) {
                    Ok(n) => n,
                    Err(message) => {
                        let mut error = Error::new(start..start + size, message);
                        if let Some(digits) = word.strip_suffix("u8")
                            && matches!(integer(digits), Ok(Token::Number(256)))
                            && let [.., (a, Token::Byte(_), b), (_, Token::Fixed(".."), _)] =
                                tokens.as_slice()
                        {
                            error
                                .message
                                .push_str(&format!(", use `{}..=255u8`", &source[*a..*b]));
                        }
                        errors.push(error);
                        Token::Number(0)
                    }
                },
                _ => Token::Name(word),
            };
            (token, size)
        } else if rest.starts_with("..=") {
            (Token::Fixed("..="), 3)
        } else if matches!(
            rest.get(..2),
            Some("=>" | ".." | "->" | "==" | "!=" | "+=" | "-=" | "<=" | ">=" | "&&" | "||")
        ) {
            (Token::Fixed(&rest[..2]), 2)
        } else if b"(){}[],.:;!?+-=<>&|*/%".contains(&first) {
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
    // A closing angle followed by a member selects a type receiver.
    // Mark its opening angle so ordinary comparisons stay unambiguous.
    let mut angles = Vec::new();
    let mut scopes = Vec::new();
    for i in 0..tokens.len() {
        // copy x is ownership syntax. copy(...) names a function.
        if tokens[i].1 == Token::Fixed("copy")
            && (matches!(tokens.get(i + 1), Some((_, Token::Fixed("("), _)))
                || i > 0 && tokens[i - 1].1 == Token::Fixed("fn"))
        {
            tokens[i].1 = Token::Name("copy");
        }
        // A colon also starts a typed match arm. A comma also occurs
        // in enums and field selections. Leave `Name { name }` for blocks.
        if let [
            (.., Token::Name(name), _),
            (_, Token::Fixed("{"), _),
            (_, Token::Name(_), _),
            (_, Token::Fixed(separator @ (":" | ",")), _),
            ..,
        ] = &tokens[i..]
            && !matches!(tokens.get(i + 5), Some((_, Token::Fixed("=>"), _)))
            && !matches!(
                i.checked_sub(1).map(|p| &tokens[p].1),
                Some(Token::Fixed("struct" | "enum" | "implements"))
            )
        {
            tokens[i].1 = match (*name, *separator) {
                ("only", ",") => Token::FieldSelector(Selection::Only),
                ("without", ",") => Token::FieldSelector(Selection::Without),
                _ => Token::Constructor(name),
            };
        }
        if matches!(
            &tokens[i..],
            [
                (_, Token::Name("const"), _),
                (_, Token::Name(_), _),
                (_, Token::Fixed(":"), _),
                ..
            ]
        ) {
            tokens[i].1 = Token::Fixed("const");
        }
        // Keep `effects` as an ordinary name outside a set declaration.
        if matches!(
            &tokens[i..],
            [
                (_, Token::Name("effects"), _),
                (_, Token::Name(_), _),
                (_, Token::Fixed("=" | "<"), _),
                ..
            ]
        ) {
            tokens[i].1 = Token::Fixed("effects");
        }
        match tokens[i].1 {
            Token::Name(word @ ("only" | "without" | "allocator" | "grant" | "as")) => {
                tokens[i].1 = Token::Fixed(word)
            }
            Token::Fixed("<") => angles.push(i),
            Token::Fixed(">") => {
                let Some(open) = angles.pop() else { continue };
                if matches!(tokens.get(i + 1), Some((_, Token::Fixed("."), _))) {
                    tokens[open].1 = Token::TypeOpen;
                } else if open >= 2
                    && i == open + 2
                    && matches!(tokens.get(i + 1), Some((_, Token::Fixed("("), _)))
                    && !matches!(tokens[open - 2].1, Token::Fixed("fn" | "handler" | "impl"))
                    && name(&tokens[open - 1].1).is_some()
                    && name(&tokens[open + 1].1).is_some()
                {
                    tokens[open].1 = Token::CallOpen;
                }
            }
            // A type argument can include a braced refinement or field set.
            // Comparisons inside the braces belong to a separate scope.
            Token::Fixed("{") => scopes.push(std::mem::take(&mut angles)),
            Token::Fixed("}") => angles = scopes.pop().unwrap_or_default(),
            Token::Fixed(";") => angles.clear(),
            _ => {}
        }
    }
    tokens
}

pub fn lex<'a>(source: &'a str, errors: &mut Vec<Error>) -> Vec<Spanned<'a>> {
    let tokens = tokens(source, errors);
    if tokens.iter().all(|t| t.1 != Token::Name("forbids")) {
        return tokens;
    }
    // A parameter after a callback restriction starts with name and colon.
    // Keep that comma outside the list.
    let mut out = Vec::new();
    let mut iter = tokens.into_iter();
    while let Some((start, token, end)) = iter.next() {
        if token != Token::Name("forbids") {
            out.push((start, token, end));
            continue;
        }
        let mut words = vec![];
        let mut last = end;
        while let Some((_, Token::Name(word), end)) = iter.as_slice().first() {
            words.push((*word).into());
            last = *end;
            iter.next();
            let mut probe = iter.as_slice().iter();
            if !matches!(probe.next(), Some((_, Token::Fixed(","), _)))
                || !matches!(probe.next(), Some((_, Token::Name(_), _)))
                || matches!(probe.next(), Some((_, Token::Fixed(":"), _)))
            {
                break;
            }
            iter.next();
        }
        if words.is_empty() {
            errors.push(Error::new(start..end, "expected an execution restriction"))
        }
        out.push((start, Token::Restrictions(words), last));
    }
    out
}

// Keep the closing quote in the token span even when an escape is invalid.
fn literal(rest: &str) -> (Result<Token<'_>, &'static str>, usize) {
    let text = rest.starts_with('"');
    let start = if text { 1 } else { 2 };
    let quote = rest.as_bytes()[start - 1];
    let unfinished = if text {
        "unterminated text literal"
    } else {
        "unterminated byte literal"
    };
    let mut escaped = false;
    for (offset, ch) in rest[start..].char_indices() {
        let i = offset + start;
        if matches!(ch, '\n' | '\r') {
            return (Err(unfinished), i);
        }
        if !escaped && ch as u32 == quote as u32 {
            let token =
                decode(&rest[start..i], text).and_then(|bytes| match (quote, bytes.as_slice()) {
                    _ if text => String::from_utf8(bytes).map(Token::Text).map_err(|error| {
                        if error.utf8_error().error_len().is_some() {
                            "invalid UTF-8 in text literal"
                        } else {
                            "incomplete UTF-8 in text literal"
                        }
                    }),
                    (b'"', _) => Ok(Token::Bytes(bytes)),
                    (_, [byte]) => Ok(Token::Byte(*byte)),
                    _ => Err("expected exactly one byte"),
                });
            return (token, i + 1);
        }
        escaped = !escaped && ch == '\\';
    }
    (Err(unfinished), rest.len())
}

fn decode(text: &str, unicode: bool) -> Result<Vec<u8>, &'static str> {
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
                _ if unicode => return Err("unknown text escape"),
                _ => return Err("unknown byte escape"),
            },
            c if unicode || c.is_ascii() => c,
            _ => return Err("use \\xNN for non-ASCII bytes"),
        });
    }
    Ok(out)
}
