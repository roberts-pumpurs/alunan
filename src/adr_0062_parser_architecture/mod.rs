mod lexer;
use crate::{
    data::{Binary, Span, Ty},
    diagnostic::{Error, Result},
};
use lalrpop_util::{ParseError, lalrpop_mod};
use lexer::{Spanned, Token, lex};

// Only the recovery action pushes errors. Generated helpers forward the same vector.
lalrpop_mod!(
    #[allow(clippy::ptr_arg)]
    grammar,
    "/adr_0062_parser_architecture/grammar.rs"
);

pub struct Function {
    pub name: String,
    pub params: Vec<(String, TypeName)>,
    pub result: TypeName,
    pub needs: Vec<TypeName>,
    pub span: Span,
    pub body: Vec<Stmt>,
}

pub struct TypeName {
    pub name: String,
    pub args: Vec<TypeName>,
    pub span: Span,
}

pub struct Expr {
    pub kind: Kind,
    pub span: Span,
}

pub enum Kind {
    Name(String),
    Constant(usize, Ty),
    Not(Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Method(Box<Expr>, String, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Try(Box<Expr>, Span),
}

pub struct Stmt {
    pub kind: Statement,
    pub span: Span,
}

pub enum Statement {
    Let(String, bool, Expr),
    Increment(String, Expr),
    If(Expr, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Return(Expr),
    Eval(Expr, bool),
    Tail(Expr),
}

fn binary(left: Expr, op: Binary, right: Expr) -> Expr {
    Expr {
        span: left.span.start..right.span.end,
        kind: Kind::Binary(op, Box::new(left), Box::new(right)),
    }
}

type Issue<'a> = ParseError<usize, Token<'a>, &'static str>;

fn diagnostic(issue: Issue<'_>, tokens: &[Spanned<'_>]) -> Error {
    let (span, expected) = match issue {
        ParseError::UnrecognizedToken {
            token: (start, _, end),
            expected,
        } => (start..end, expected),
        ParseError::UnrecognizedEof { location, expected } => (location..location, expected),
        ParseError::ExtraToken {
            token: (start, _, end),
        } => return Error::new(start..end, "unexpected token"),
        ParseError::InvalidToken { location } => {
            return Error::new(location..location, "invalid token");
        }
        ParseError::User { error } => return Error::new(0..0, error),
    };
    let wants = |s: &str| expected.iter().any(|e| e.trim_matches('"') == s);
    if wants(";") && !(span.is_empty() && wants("}")) {
        // Point to the insertion site, even when a comment precedes the next token.
        let preceding = tokens.partition_point(|(_, _, end)| *end <= span.start);
        let at = tokens[..preceding].last().map_or(span.start, |t| t.2);
        return Error::new(at..at, "expected `;` after the statement");
    }
    let message = if expected.len() == 1 {
        format!("expected `{}`", expected[0].trim_matches('"'))
    } else if span.is_empty() && wants("}") {
        "expected `}` to close the block".into()
    } else if wants(")") {
        "expected `)` or `,` in argument list".into()
    } else {
        "expected an expression".into()
    };
    Error::new(span, message)
}

fn recover(source: &str) -> (Vec<Function>, Vec<Error>) {
    let mut errors = Vec::new();
    let tokens = lex(source, &mut errors);
    let parser = grammar::FunctionParser::new();
    let mut functions = Vec::new();
    // A missing closing brace must not swallow the next declaration.
    let mut remaining = tokens.as_slice();
    while !remaining.is_empty() {
        let end = remaining[1..]
            .iter()
            .position(|(_, t, _)| *t == Token::Fixed("fn"))
            .map_or(remaining.len(), |i| i + 1);
        let (chunk, rest) = remaining.split_at(end);
        let mut issues = Vec::new();
        match parser.parse(&mut issues, chunk.iter().copied().map(Ok)) {
            Ok(function) => functions.push(function),
            Err(issue) => issues.push(issue),
        }
        errors.extend(issues.into_iter().map(|issue| diagnostic(issue, chunk)));
        remaining = rest;
    }
    if functions.is_empty() && errors.is_empty() {
        errors.push(Error::new(
            source.len()..source.len(),
            "expected a function",
        ));
    }
    (functions, errors)
}

pub fn parse(source: &str) -> Result<Vec<Function>> {
    let (functions, errors) = recover(source);
    if let Some(error) = Error::combine(errors) {
        return Err(error);
    }
    Ok(functions)
}

#[cfg(test)]
mod tests;
