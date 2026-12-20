use std::fmt::Write;
use std::io::{self, Read};
use std::iter::Peekable;
use std::process::ExitCode;
use std::str::Chars;

struct Parser<'a> {
    chars: Peekable<Chars<'a>>,
}

impl Parser<'_> {
    fn whitespace(&mut self) {
        while let Some(' ' | '\t' | '\n' | '\r') = self.chars.peek() {
            self.chars.next();
        }
    }

    fn take(&mut self, token: char) -> bool {
        self.whitespace();
        self.chars.next_if_eq(&token).is_some()
    }

    fn hex_quad(&mut self) -> Option<u32> {
        let mut value = 0;
        for _ in 0..4 {
            value = value * 16 + self.chars.next()?.to_digit(16)?;
        }
        Some(value)
    }

    fn unicode_escape(&mut self) -> Option<char> {
        let high = self.hex_quad()?;
        if !(0xd800..=0xdbff).contains(&high) {
            return char::from_u32(high);
        }
        if self.chars.next()? != '\\' || self.chars.next()? != 'u' {
            return None;
        }
        let low = self.hex_quad()?;
        if !(0xdc00..=0xdfff).contains(&low) {
            return None;
        }
        char::from_u32(0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00))
    }

    fn string(&mut self) -> Option<String> {
        if !self.take('"') {
            return None;
        }
        let mut value = String::new();
        loop {
            let c = match self.chars.next()? {
                '"' => return Some(value),
                '\\' => match self.chars.next()? {
                    c @ ('"' | '\\' | '/') => c,
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => self.unicode_escape()?,
                    _ => return None,
                },
                '\x00'..='\x1f' => return None,
                c => c,
            };
            value.push(c);
        }
    }

    fn id(&mut self) -> Option<u16> {
        self.whitespace();
        let mut value = self.chars.next()?.to_digit(10)? as u16;
        if value == 0 {
            return Some(0);
        }
        while let Some(c) = self.chars.next_if(char::is_ascii_digit) {
            value = value.checked_mul(10)?.checked_add(c.to_digit(10)? as u16)?;
        }
        Some(value)
    }

    fn issue(&mut self) -> Option<(u16, String)> {
        if !self.take('{') {
            return None;
        }
        let mut id = None;
        let mut title = None;
        loop {
            let key = self.string()?;
            if !self.take(':') {
                return None;
            }
            match key.as_str() {
                "id" if id.is_none() => id = Some(self.id()?),
                "title" if title.is_none() => {
                    let text = self.string()?;
                    if !text.is_ascii() {
                        return None;
                    }
                    title = Some(text);
                }
                "id" | "title" => return None,
                _ => {
                    self.string()?;
                }
            }
            if self.take('}') {
                return Some((id?, title?));
            }
            if !self.take(',') {
                return None;
            }
        }
    }
}

fn export(input: &str) -> Option<String> {
    let mut parser = Parser {
        chars: input.chars().peekable(),
    };
    if !parser.take('[') {
        return None;
    }
    let mut csv = String::from("id,title\n");
    if !parser.take(']') {
        loop {
            let (id, title) = parser.issue()?;
            writeln!(csv, "{id},\"{}\"", title.replace('"', "\"\"")).unwrap();
            if parser.take(']') {
                break;
            }
            if !parser.take(',') {
                return None;
            }
        }
    }
    parser.whitespace();
    parser.chars.next().is_none().then_some(csv)
}

fn main() -> ExitCode {
    let mut input = String::new();
    if io::stdin().read_to_string(&mut input).is_err() {
        return ExitCode::from(2);
    }
    let Some(csv) = export(&input) else {
        return ExitCode::from(2);
    };
    print!("{csv}");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::export;

    #[test]
    fn keeps_order_and_quotes_csv_fields() {
        assert_eq!(
            export(include_str!("examples/issues.json")).as_deref(),
            Some(include_str!("examples/issues.csv"))
        );
    }

    #[test]
    fn empty_array_has_only_the_header() {
        assert_eq!(export(" [\n] \t").as_deref(), Some("id,title\n"));
    }

    #[test]
    fn decodes_keys_and_values_before_csv_escaping() {
        let input = r#"[
            {"\u0069d":65535,"title":"\u0022\/\\\r\n\t\b\f\u007f"},
            {"extra":"\uD83D\uDE00, }","title":"","id":0}
        ]"#;
        assert_eq!(
            export(input).as_deref(),
            Some("id,title\n65535,\"\"\"/\\\r\n\t\x08\x0c\x7f\"\n0,\"\"\n")
        );
    }

    #[test]
    fn rejects_the_whole_export_for_an_invalid_later_issue() {
        for invalid in [
            r#"{"title":"missing ID"}"#,
            r#"{"id":1}"#,
            r#"{"id":-1,"title":"negative"}"#,
            r#"{"id":65536,"title":"overflow"}"#,
            r#"{"id":1.5,"title":"fraction"}"#,
            r#"{"id":"7","title":"string ID"}"#,
            r#"{"id":1,"title":null}"#,
            r#"{"id":1,"title":"café"}"#,
            r#"{"id":1,"title":"\u0080"}"#,
        ] {
            let input = format!(r#"[{{"id":1,"title":"valid"}},{invalid}]"#);
            assert_eq!(export(&input), None, "{invalid}");
        }
    }
}
