pub(crate) mod lexer;
pub(crate) mod names;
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

pub type StructParameters = (Vec<String>, Vec<(String, Span)>);

pub struct Constant {
    pub name: String,
    pub ty: TypeName,
    pub value: Option<Vec<u8>>,
    pub span: Span,
}

pub struct StructField {
    pub position: usize,
    pub public: bool,
    pub name: String,
    pub ty: TypeName,
}

pub enum Declaration {
    Import {
        path: String,
        span: Span,
    },
    Constants {
        name: String,
        contract: Option<String>,
        members: Vec<Constant>,
        span: Span,
    },
    Trait {
        parameter: Vec<String>,
        name: String,
        methods: Vec<Header>,
        span: Span,
    },
    Impl {
        brand: Option<(String, (String, Span))>,
        lifetimes: Vec<(String, Span)>,
        arguments: Vec<(String, Span)>,
        bound: Option<String>,
        effects: Vec<Vec<Need>>,
        record: String,
        methods: Vec<Function>,
        span: Span,
    },
    Struct {
        lifetimes: Vec<(String, Span)>,
        name: String,
        parameters: Vec<String>,
        marker: Option<String>,
        fields: Vec<StructField>,
        span: Span,
    },
    Enum {
        name: String,
        variants: Vec<Variant>,
        span: Span,
    },
    PolicyAlias {
        name: String,
        parameter: String,
        contract: String,
        ty: TypeName,
        span: Span,
    },
    Alias {
        name: String,
        brand: Option<String>,
        parameter: Option<Vec<(String, String)>>,
        ty: TypeName,
        span: Span,
    },
    Function(Function),
    Effects {
        name: String,
        parameters: Vec<String>,
        members: Vec<TypeName>,
        span: Span,
    },
    Effect {
        name: String,
        parameter: Option<Generic>,
        operations: Vec<Header>,
        span: Span,
    },
    Handler {
        name: String,
        brands: Vec<String>,
        captures: Vec<StateParam>,
        effect: TypeName,
        methods: Vec<Function>,
        span: Span,
    },
}

pub struct Function {
    pub public: bool,
    pub header: Header,
    pub body: Vec<Stmt>,
}

#[derive(Clone)]
pub enum Parameter {
    Value {
        site: Span,
        mutable: bool,
        name: String,
        ty: TypeName,
    },
    Callback {
        name: String,
        lifetimes: Vec<(String, Span)>,
        params: Vec<TypeName>,
        result: Option<TypeName>,
        variable: Option<String>,
        forbids: Vec<String>,
        span: Span,
    },
}

#[derive(Clone)]
pub struct Generic {
    pub arguments: Vec<String>,
    pub name: String,
    pub bound: Option<(String, Span)>,
}

#[derive(Clone)]
pub struct Need {
    pub ty: TypeName,
    pub alias: Option<Span>,
}

#[derive(Clone)]
pub struct Header {
    pub forbids: Vec<String>,
    pub generics: Vec<Generic>,
    pub name: String,
    pub params: Vec<Parameter>,
    pub result: TypeName,
    pub from: Vec<String>,
    pub needs: Vec<Need>,
    pub span: Span,
}

pub type LimitClause = Vec<(LimitExpr, Binary, LimitExpr)>;

#[derive(Clone)]
pub enum Bound {
    Stored(Option<crate::ownership::Access>, Vec<(String, Span)>),
    ValueFields(Vec<(String, (String, Span))>),
    Lifetime(String, Span),
    BorrowFields(Vec<crate::adr_0023_mixed_field_borrows::Field>),
    Fields(
        crate::adr_0021_typed_remainders::Selection,
        Vec<(String, crate::data::Span)>,
    ),
    Predicate {
        binder: String,
        function: String,
        policy: Option<(String, Span)>,
        argument: String,
    },
    Compare {
        binder: String,
        tests: Vec<LimitClause>,
    },
    Apply(Vec<LimitExpr>),
}

#[derive(Clone)]
pub enum LimitExpr {
    Call(String, Vec<LimitExpr>),
    Literal(usize),
    Name(String),
    Length(String, String),
}

#[derive(Clone)]
pub struct TypeName {
    pub bound: Option<Bound>,
    pub name: String,
    pub args: Vec<TypeName>,
    pub span: Span,
}

pub struct Expr {
    pub kind: Kind,
    pub span: Span,
}

pub struct StateParam {
    pub site: Span,
    pub name: String,
    pub access: crate::ownership::Access,
    pub ty: TypeName,
}

pub struct StateArg {
    pub access: crate::ownership::Access,
    pub name: String,
    pub span: Span,
}

pub struct Arm {
    pub variant: Option<String>,
    pub pattern: Pattern,
    pub body: Vec<Stmt>,
    pub span: Span,
}

pub struct Variant {
    pub name: String,
    pub payload: Vec<TypeName>,
    pub span: Span,
}

pub struct RangeEnd {
    pub end: Expr,
    pub inclusive: bool,
}

pub type BoundName = (String, Span);

pub enum Pattern {
    Integer(Box<(Expr, Option<RangeEnd>)>),
    Pair([BoundName; 2]),
    Empty,
    Variant(String, String, Vec<BoundName>),
    Bool(bool),
    Binding(BoundName, Option<String>),
}

pub struct FieldInit {
    pub name: String,
    pub span: Span,
    pub value: Expr,
}

pub enum Kind {
    Array(u8, usize),
    If(Box<Branch>, Vec<Stmt>),
    GrantScope {
        directory: (String, crate::data::Span),
        handle: (String, crate::data::Span),
        grant: (String, crate::data::Span),
        body: Vec<Stmt>,
    },
    AllocatorScope {
        pool: (String, crate::data::Span),
        handle: (String, crate::data::Span),
        brand: (String, crate::data::Span),
        body: Vec<Stmt>,
    },
    Construct(String, Vec<FieldInit>),
    FieldLocal(String),
    Applied(TypeName),
    SliceLiteral(Vec<Expr>),
    Pair(Box<Expr>, Box<Expr>),
    Block {
        attempt: bool,
        result: TypeName,
        body: Vec<Stmt>,
    },
    Match(Box<Expr>, Vec<Arm>),
    Name(String),
    Borrow(String),
    Shared(String),
    Move(String),
    Copy(String),
    Slice(String, Box<Expr>, Box<Expr>),
    Range(Box<Expr>, Box<Expr>, Box<Expr>),
    Constant(usize, Ty),
    Negative(usize),
    Text(String),
    Bytes(Vec<u8>),
    Deref(Box<Expr>),
    Not(Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Catch(Box<Expr>, Option<TypeName>),
    Handle(Box<Expr>, String, Vec<StateArg>, Span),
    Member(Box<Expr>, String),
    Method(Box<Expr>, String, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    PolicyCall(String, (String, Span), Vec<Expr>),
    Comptime(String, Vec<Expr>),
    Call(String, Vec<Expr>),
    Try(Box<Expr>, Span),
}

pub struct Stmt {
    pub kind: Statement,
    pub span: Span,
}

pub struct LetElse {
    pub ty: Option<TypeName>,
    pub input: Expr,
    pub arms: [Arm; 2],
}

impl LetElse {
    pub fn name(&self) -> &String {
        let Pattern::Binding((name, _), _) = &self.arms[0].pattern else {
            unreachable!("let-else binds one name")
        };
        name
    }
}

pub enum Branch {
    Bool(Expr, Vec<Stmt>),
    Let {
        name: String,
        input: Span,
        guard: Option<Expr>,
        arm: Box<Arm>,
    },
}

impl Branch {
    pub fn body(&self) -> &[Stmt] {
        match self {
            Self::Bool(_, body) => body,
            Self::Let { arm, .. } => &arm.body,
        }
    }
}

pub enum Statement {
    LetElse(Box<LetElse>),
    Split(
        Vec<(String, crate::data::Span)>,
        Option<(String, crate::data::Span)>,
        Expr,
    ),
    Unpack([BoundName; 2], Expr),
    Let(BoundName, bool, Option<TypeName>, Expr),
    Defer(crate::defer::Timing, Expr),
    Store(Expr, Option<Binary>, Expr),
    If(Branch, Option<Vec<Stmt>>),
    While(Expr, Vec<Stmt>),
    Break,
    Loop(Vec<Stmt>),
    For(Vec<Stmt>),
    Return(Expr),
    Eval(Expr, bool),
    Tail(Expr),
}

fn cursor_loop(item: BoundName, step: Expr, body: Vec<Stmt>, span: Span) -> Statement {
    let arms = vec![
        Arm {
            variant: Some("Some".into()),
            pattern: Pattern::Binding(item, None),
            body,
            span: span.clone(),
        },
        Arm {
            variant: Some("None".into()),
            pattern: Pattern::Empty,
            body: vec![Stmt {
                kind: Statement::Break,
                span: span.clone(),
            }],
            span: span.clone(),
        },
    ];
    let pull = Expr {
        kind: Kind::Match(Box::new(step), arms),
        span: span.clone(),
    };
    Statement::For(vec![Stmt {
        kind: Statement::Eval(pull, false),
        span,
    }])
}

fn binary(left: Expr, op: Binary, right: Expr) -> Expr {
    Expr {
        span: left.span.start..right.span.end,
        kind: Kind::Binary(op, Box::new(left), Box::new(right)),
    }
}

type ParseDiagnostic = (Span, &'static str);
type Issue<'a> = ParseError<usize, Token<'a>, ParseDiagnostic>;

fn diagnostic(issue: Issue<'_>, tokens: &[Spanned<'_>]) -> Error {
    let (span, expected) = match issue {
        ParseError::UnrecognizedToken {
            token: (start, Token::MinMagnitude, end),
            ..
        } => return Error::new(start..end, "positive literal does not fit i64"),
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
        ParseError::User {
            error: (span, message),
        } => return Error::new(span, message),
    };
    let wants = |s: &str| expected.iter().any(|e| e.trim_matches('"') == s);
    let preceding = tokens.partition_point(|(_, _, end)| *end <= span.start);
    if let Some((_, Token::Fixed("let"), _)) = tokens.get(preceding)
        && matches!(
            tokens[..preceding].last(),
            Some((_, Token::Fixed("&&" | "||" | "!"), _))
        )
    {
        return Error::new(
            span,
            "put one pattern first in `if let`, use a nested test for another pattern",
        );
    }
    if wants("number")
        && !wants("identifier")
        && let [.., (_, Token::Fixed(".." | "..="), _)] = &tokens[..preceding]
        && tokens
            .get(preceding)
            .and_then(|(_, token, _)| lexer::name(token))
            .is_some()
    {
        return Error::new(
            span,
            "expected an integer literal, use an `if` comparison for a name in scope",
        );
    }
    if wants(".")
        && let [.., (_, Token::Name(_), _)] = &tokens[..preceding]
        && let [
            (_, Token::Fixed("{"), _),
            (start, token, end),
            (_, Token::Fixed("}"), _),
            ..,
        ] = &tokens[preceding..]
        && let Some(name) = lexer::name(token)
    {
        return Error::new(
            *start..*end,
            format!("use `{{ {name}, }}` or `{{ {name}: {name} }}` for a single field"),
        );
    }
    let missing_else = expected.len() == 1 && wants("else");
    if missing_else || wants(";") && !(span.is_empty() && wants("}")) {
        // Point to the insertion site, even when a comment precedes the next token.
        let at = tokens[..preceding].last().map_or(span.start, |t| t.2);
        let message = if missing_else {
            "expected `else` after the value branch"
        } else {
            "expected `;` after the statement"
        };
        return Error::new(at..at, message);
    }
    let message = if expected.len() == 1 {
        format!("expected `{}`", expected[0].trim_matches('"'))
    } else if wants("{") && wants("if") && expected.len() == 2 {
        "expected `{` or `if` after `else`".into()
    } else if span.is_empty() && wants("}") {
        "expected `}` to close the block".into()
    } else if wants(")") {
        "expected `)` or `,` in argument list".into()
    } else {
        "expected an expression".into()
    };
    Error::new(span, message)
}

#[cfg(test)]
fn recover(source: &str) -> (Vec<Declaration>, Vec<Error>) {
    recover_at(source, 0, &mut None)
}

pub fn name_positions(source: &str) -> Result<names::Names> {
    let mut names = Some(names::Names::default());
    let (_, errors) = recover_at(source, 0, &mut names);
    if let Some(error) = Error::combine(errors) {
        return Err(error);
    }
    Ok(names.unwrap())
}

fn recover_at(
    source: &str,
    offset: usize,
    names: &mut Option<names::Names>,
) -> (Vec<Declaration>, Vec<Error>) {
    let mut errors = Vec::new();
    let mut tokens = lex(source, &mut errors);
    crate::adr_0070_core_by_default::flat_imports(&mut tokens);
    if offset != 0 {
        for (start, _, end) in &mut tokens {
            *start += offset;
            *end += offset;
        }
        for error in &mut errors {
            error.span.start += offset;
            error.span.end += offset;
        }
    }
    let parser = grammar::DeclarationParser::new();
    let mut declarations = Vec::new();
    // A declaration boundary lets us continue even after a missing brace.
    // Functions inside an effect or handler belong to that declaration.
    let mut remaining = tokens.as_slice();
    while !remaining.is_empty() {
        let group = matches!(
            remaining[0].1,
            Token::Fixed("effect" | "handler" | "trait" | "impl")
        );
        let mut depth = 0usize;
        let mut end = remaining.len();
        let prefix = if matches!(remaining[0].1, Token::Fixed("pub")) {
            2
        } else {
            1
        };
        for (i, (_, token, _)) in remaining.iter().enumerate().skip(prefix) {
            match token {
                Token::Fixed("pub")
                    if depth != 0
                        && (group
                            || !matches!(
                                remaining.get(i + 1),
                                Some((_, Token::Fixed("fn"), _))
                            )) => {}
                Token::Fixed(
                    "import" | "pub" | "trait" | "impl" | "struct" | "enum" | "type" | "effects"
                    | "effect" | "handler",
                ) => {
                    end = i;
                    break;
                }
                Token::Fixed("fn")
                    if (!group || depth == 0)
                        && !matches!(
                            remaining.get(i + 1),
                            Some((_, Token::Fixed("(" | "<"), _))
                        ) =>
                {
                    end = i;
                    break;
                }
                Token::Fixed("{") => depth += 1,
                Token::Fixed("}") => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        let (chunk, rest) = remaining.split_at(end);
        let mut issues = Vec::new();
        match parser.parse(&mut issues, names, chunk.iter().cloned().map(Ok)) {
            Ok(declaration) => {
                if let Some(names) = names {
                    names.declaration(&declaration, chunk[0].0..chunk.last().unwrap().2);
                }
                declarations.push(declaration);
            }
            Err(issue) => issues.push(issue),
        }
        errors.extend(issues.into_iter().map(|issue| diagnostic(issue, chunk)));
        remaining = rest;
    }
    if declarations.is_empty() && errors.is_empty() {
        errors.push(Error::new(
            offset + source.len()..offset + source.len(),
            "expected a declaration",
        ));
    }
    (declarations, errors)
}

pub fn parse(source: &str) -> Result<Vec<Declaration>> {
    parse_at(source, 0)
}

pub fn parse_at(source: &str, offset: usize) -> Result<Vec<Declaration>> {
    let (declarations, errors) = recover_at(source, offset, &mut None);
    if let Some(error) = Error::combine(errors) {
        return Err(error);
    }
    Ok(declarations)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod field_tests;

#[cfg(test)]
mod let_else_tests;
