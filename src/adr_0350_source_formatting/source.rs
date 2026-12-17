mod parse;

use crate::{
    diagnostic::Error,
    syntax::{
        lexer::{self, Token},
        names::Space,
    },
};
use std::path::Path;

pub(super) fn format(path: &Path, source: &str) -> Result<String, String> {
    let report = |e: Error| e.render(&path.to_string_lossy(), source);
    let mut errors = Vec::new();
    let tokens = lexer::tokens(source, &mut errors);
    if let Some(error) = Error::combine(errors) {
        return Err(report(error));
    }
    let names = parse::check(source, &tokens).map_err(report)?;
    let mut output = String::with_capacity(source.len());
    let mut stack = Vec::new();
    let mut effects_at = None;
    let mut previous = Piece::default();
    let mut offset = 0;
    let mut i = 0;
    for line in source.split_inclusive('\n') {
        let end = offset + line.len();
        let mut first = true;
        while let Some(&(start, ref token, stop)) = tokens.get(i)
            && start < end
        {
            let word = &source[start..stop];
            let next = tokens.get(i + 1).map(|t| &t.1);
            let role = previous.next_role(
                word,
                token,
                next,
                stack.last(),
                names.references.get(&start),
            );
            let current = Piece { word, role };
            if matches!(word, "}" | "]" | ")") || role == Role::GenericClose {
                stack.pop();
            }
            if matches!(word, "needs" | "forbids") {
                effects_at = Some(stack.len());
            } else if effects_at.is_some_and(|depth| {
                stack.len() < depth || (stack.len() == depth && matches!(word, "{" | ";"))
            }) {
                effects_at = None;
            }
            if first {
                let continuation = matches!(
                    word,
                    "->" | "needs" | "forbids" | "from" | "implements" | "&&" | "||" | "." | "|"
                ) || matches!(
                    previous.word,
                    "&&" | "||" | "=" | "=>" | "+" | "-" | "/" | "%"
                ) || previous.word == "," && effects_at == Some(stack.len())
                    || word == "with" && !matches!(next, Some(Token::Fixed("allocator" | "grant")));
                indent(&mut output, stack.len() + usize::from(continuation));
                first = false;
            } else if space(previous, current) {
                output.push(' ');
            }
            output.push_str(word);
            if matches!(word, "{" | "[" | "(") || role == Role::GenericOpen {
                stack.push(role);
            }
            previous = current;
            offset = stop;
            i += 1;
        }
        let tail = &source[offset..end];
        let body = tail.trim_start_matches([' ', '\t', '\x0c', '\x0b']);
        if body.starts_with("//") {
            if first {
                indent(&mut output, stack.len());
            } else {
                output.push(' ');
            }
        }
        output.push_str(body);
        offset = end;
    }
    Ok(output)
}

fn indent(output: &mut String, depth: usize) {
    for _ in 0..depth {
        output.push_str("    ");
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Role {
    #[default]
    Plain,
    Value,
    GenericHead,
    Prefix,
    Path,
    ImportOpen,
    ImportClose,
    GenericOpen,
    GenericClose,
}

#[derive(Clone, Copy, Default)]
struct Piece<'a> {
    word: &'a str,
    role: Role,
}

impl Piece<'_> {
    fn value(self) -> bool {
        matches!(
            self.role,
            Role::Value | Role::GenericHead | Role::GenericClose
        )
    }

    fn next_role(
        self,
        word: &str,
        token: &Token<'_>,
        next: Option<&Token<'_>>,
        enclosing: Option<&Role>,
        reference: Option<&Space>,
    ) -> Role {
        use Role::*;
        match word {
            ":" if next == Some(&Token::Fixed(":")) || self.word == ":" => Path,
            "{" if self.role == Path || self.word == "use" => ImportOpen,
            "}" if enclosing == Some(&ImportOpen) => ImportClose,
            "<" if matches!(token, Token::TypeOpen | Token::CallOpen)
                || matches!(self.word, "impl" | "fn" | "Catch" | ":")
                || self.role == GenericHead =>
            {
                GenericOpen
            }
            ">" if enclosing == Some(&GenericOpen) => GenericClose,
            "!" | "&" => Prefix,
            "-" if !self.value() => Prefix,
            "*" if self.word == "." => Value,
            ")" | "]" | "}" | "?" | "true" | "false" | "CatchPanic" => Value,
            _ if reference == Some(&Space::Type)
                || matches!(
                    self.word,
                    "fn" | "trait" | "struct" | "handler" | "effect" | "effects" | "type" | "as"
                ) =>
            {
                GenericHead
            }
            _ if matches!(token, Token::Lifetime(_)) => Plain,
            _ if !matches!(token, Token::Fixed(_))
                || matches!(word, "allocator" | "grant" | "only" | "without" | "as") =>
            {
                Value
            }
            _ => Plain,
        }
    }
}

fn space(left: Piece<'_>, right: Piece<'_>) -> bool {
    use Role::*;
    match (left.word, right.word) {
        ("&", "&") => true,
        (_, ")" | "]" | "," | ";" | ":" | "." | "?") | ("(" | "[" | "." | ".." | "..=", _) => false,
        ("{", "}") => false,
        _ if matches!(left.role, Prefix | Path | ImportOpen | GenericOpen)
            || matches!(right.role, ImportClose | GenericOpen | GenericClose) =>
        {
            false
        }
        (_, "(") => !left.value() && !matches!(left.word, "pub" | "fn"),
        (_, "[") => !left.value(),
        (_, ".." | "..=") => !left.value(),
        _ => true,
    }
}

#[cfg(test)]
mod tests;
