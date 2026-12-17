use crate::{
    diagnostic::{Error, Result},
    syntax::{self, lexer::Spanned, names::Names},
};

pub(super) fn check(source: &str, tokens: &[Spanned<'_>]) -> Result<Names> {
    let mut input = Input {
        source,
        tokens,
        i: 0,
    };
    let mut bytes = source.as_bytes().to_vec();
    let mut modules = Vec::new();
    let mut braces = Vec::new();
    let mut imports = Vec::new();
    let mut paths = Vec::new();
    let mut has_declarations = false;
    while input.i < tokens.len() {
        let start = input.i;
        let module = braces.is_empty();
        let boundary = start == 0 || matches!(input.at(start - 1), "{" | ";" | "}");
        if input.eat("pub") {
            input.visibility()?;
            if !module {
                input.blank(&mut bytes, start + 1);
                continue;
            }
            if !boundary
                || !matches!(
                    input.word(),
                    "mod"
                        | "use"
                        | "trait"
                        | "struct"
                        | "enum"
                        | "fn"
                        | "effect"
                        | "effects"
                        | "handler"
                        | "type"
                )
            {
                return Err(input.error("expected a public declaration"));
            }
            input.blank(&mut bytes, start);
        }
        if module && boundary && input.eat("mod") {
            input.name()?;
            if input.eat("{") {
                modules.push(start);
            } else {
                input.expect(";")?;
            }
            input.blank(&mut bytes, start);
        } else if boundary
            && input.word() == "use"
            && (module || input.at(input.i + 1) == "{" || is_name(input.at(input.i + 1)))
        {
            input.i += 1;
            if let Some(&open) = braces.last() {
                imports.push((open, start));
            }
            input.import(module)?;
            input.blank(&mut bytes, start);
        } else if input.word() == "}" && module {
            modules.pop().ok_or_else(|| input.error("unexpected }"))?;
            if !boundary {
                return Err(input.error("incomplete module declaration"));
            }
            input.i += 1;
            input.blank(&mut bytes, start);
        } else {
            has_declarations = true;
            if input.word() == "{" {
                braces.push(tokens[input.i].0);
            } else if input.word() == "}" {
                braces.pop();
            } else if input.qualified() {
                let first = input.i;
                while input.qualified() {
                    input.name()?;
                    input.i += 2;
                }
                input.blank(&mut bytes, first);
                input.name()?;
                paths.push(tokens[input.i - 1].0);
                continue;
            }
            input.i += 1;
        }
    }
    if let Some(&open) = modules.last() {
        return Err(input.error_at(open, "unclosed module"));
    }
    if !has_declarations {
        return Ok(Names::default());
    }

    let names = syntax::name_positions(&String::from_utf8(bytes).unwrap())?;
    for (open, start) in imports {
        if !names.blocks.contains_key(&open) {
            return Err(input.error_at(start, "use requires a statement block"));
        }
    }
    for pos in paths {
        if !names.references.contains_key(&pos) {
            return Err(Error::new(pos..pos, "expected a path in a reference"));
        }
    }
    Ok(names)
}

fn is_name(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && word.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

struct Input<'a> {
    source: &'a str,
    tokens: &'a [Spanned<'a>],
    i: usize,
}

impl Input<'_> {
    fn at(&self, i: usize) -> &str {
        self.tokens
            .get(i)
            .map_or("", |&(a, _, b)| &self.source[a..b])
    }

    fn word(&self) -> &str {
        self.at(self.i)
    }

    fn error_at(&self, i: usize, message: &str) -> Error {
        let end = self.source.len();
        let span = self.tokens.get(i).map_or(end..end, |&(a, _, b)| a..b);
        Error::new(span, message)
    }

    fn error(&self, message: &str) -> Error {
        self.error_at(self.i, message)
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.word() != word {
            return false;
        }
        self.i += 1;
        true
    }

    fn expect(&mut self, word: &str) -> Result<()> {
        if self.eat(word) {
            Ok(())
        } else {
            Err(self.error(&format!("expected `{word}`")))
        }
    }

    fn qualified(&self) -> bool {
        self.at(self.i + 1) == ":" && self.at(self.i + 2) == ":"
    }

    fn name(&mut self) -> Result<()> {
        if !is_name(self.word()) {
            return Err(self.error("expected a name"));
        }
        self.i += 1;
        Ok(())
    }

    fn blank(&self, bytes: &mut [u8], start: usize) {
        if start < self.i {
            bytes[self.tokens[start].0..self.tokens[self.i - 1].2].fill(b' ');
        }
    }

    fn visibility(&mut self) -> Result<()> {
        if !self.eat("(") {
            return Ok(());
        }
        if self.eat("in") {
            self.expect("crate")?;
            while self.eat(":") {
                self.expect(":")?;
                self.name()?;
            }
        } else if !self.eat("super") {
            self.expect("crate")?;
        }
        self.expect(")")
    }

    fn import(&mut self, module: bool) -> Result<()> {
        let rust = matches!(self.word(), "foreign" | "reviewed") && self.at(self.i + 1) == "rust";
        if rust {
            if !module {
                return Err(self.error("place the Rust import at module scope"));
            }
            self.i += 2;
            self.expect(":")?;
            self.expect(":")?;
            self.name()?;
            self.expect(":")?;
            self.expect(":")?;
        }
        let mut depth = 0;
        loop {
            if self.eat("{") {
                depth += 1;
                continue;
            }
            if rust || !self.eat("*") {
                self.name()?;
                if self.eat(":") {
                    self.expect(":")?;
                    if !rust || !self.eat("<") {
                        continue;
                    }
                    if self.eat("&") {
                        self.expect("mut")?;
                        self.expect("[")?;
                        self.expect("u8")?;
                        self.expect("]")?;
                    } else if self.word().parse::<usize>().is_ok() {
                        self.i += 1;
                    } else {
                        self.expect("Bytes")?;
                    }
                    self.expect(">")?;
                }
                if self.eat("as") {
                    self.name()?;
                }
            }
            while depth > 0 {
                if self.eat(",") && self.word() != "}" {
                    break;
                }
                self.expect("}")?;
                depth -= 1;
            }
            if depth == 0 {
                return self.expect(";");
            }
        }
    }
}
