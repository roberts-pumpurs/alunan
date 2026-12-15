use crate::{
    data::{Binary, Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
};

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
    Len(Box<Expr>),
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
}

struct Token<'a> {
    text: &'a str,
    span: Span,
}

fn lex(mut rest: &str) -> Result<Vec<Token<'_>>> {
    let len = rest.len();
    let mut tokens = Vec::new();
    while !rest.is_empty() {
        let start = len - rest.len();
        let byte = rest.as_bytes()[0];
        let size = if rest.starts_with("//") {
            rest = rest.split_once('\n').map_or("", |(_, after)| after);
            continue;
        } else if byte.is_ascii_whitespace() {
            rest = &rest[1..];
            continue;
        } else if byte.is_ascii_alphanumeric() || byte == b'_' {
            rest.bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count()
        } else if ["->", "==", "!=", "+=", "<=", ">=", "&&"]
            .iter()
            .any(|op| rest.starts_with(op))
        {
            2
        } else if b"(){}[],.:!?+-=<>".contains(&byte) {
            1
        } else {
            let c = rest.chars().next().unwrap();
            return Err(Error::new(
                start..start + c.len_utf8(),
                format!("unsupported character `{c}`"),
            ));
        };
        tokens.push(Token {
            text: &rest[..size],
            span: start..start + size,
        });
        rest = &rest[size..];
    }
    tokens.push(Token {
        text: "",
        span: len..len,
    });
    Ok(tokens)
}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    pos: usize,
}

pub fn parse(source: &str) -> Result<(Vec<Signature>, Vec<Vec<Stmt>>)> {
    let mut parser = Parser {
        tokens: lex(source)?,
        pos: 0,
    };
    let mut signatures: Vec<Signature> = Vec::new();
    let mut bodies = Vec::new();
    while parser.peek() != "" {
        let sig = parser.signature()?;
        if let Some(previous) = signatures.iter().find(|f| f.name == sig.name) {
            return Err(Error::new(sig.span, "duplicate function")
                .related(previous.span.clone(), "first declaration"));
        }
        signatures.push(sig);
        bodies.push(parser.block()?);
    }
    if signatures.is_empty() {
        return Err(parser.error("expected a function"));
    }
    Ok((signatures, bodies))
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &'a str {
        self.tokens[self.pos].text
    }
    fn start(&self) -> usize {
        self.tokens[self.pos].span.start
    }
    fn span(&self, start: usize) -> Span {
        start..self.tokens[self.pos - 1].span.end
    }
    fn error(&self, message: impl Into<String>) -> Error {
        Error::new(self.tokens[self.pos].span.clone(), message)
    }
    fn eat(&mut self, text: &str) -> bool {
        if self.peek() == text {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, text: &str) -> Result<()> {
        if self.eat(text) {
            Ok(())
        } else {
            Err(self.error(format!("expected `{text}`")))
        }
    }
    fn name(&mut self) -> Result<String> {
        let name = self.peek();
        if !matches!(
            name.as_bytes().first(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'_')
        ) || matches!(
            name,
            "fn" | "if"
                | "else"
                | "while"
                | "let"
                | "mut"
                | "return"
                | "true"
                | "false"
                | "needs"
                | "discard"
                | "Ok"
                | "Output"
        ) {
            return Err(self.error("expected an identifier"));
        }
        self.pos += 1;
        Ok(name.to_owned())
    }
    fn ty(&mut self) -> Result<Ty> {
        if self.eat("Result") {
            self.expect("<")?;
            let ty = if self.eat("Unit") {
                Ty::WriteResult
            } else {
                self.expect("Bool")?;
                Ty::ReportResult
            };
            self.expect(",")?;
            self.expect("WriteError")?;
            self.expect(">")?;
            return Ok(ty);
        }
        let ty = match self.peek() {
            "Bool" => Ty::Bool,
            "Bytes" => Ty::Bytes,
            "u8" => Ty::U8,
            "usize" => Ty::Usize,
            "Unit" => Ty::Unit,
            _ => return Err(self.error("unsupported type")),
        };
        self.pos += 1;
        Ok(ty)
    }
    fn signature(&mut self) -> Result<Signature> {
        let start = self.start();
        self.expect("fn")?;
        let name = self.name()?;
        self.expect("(")?;
        let mut params = Vec::new();
        if !self.eat(")") {
            loop {
                let param = self.name()?;
                if params.iter().any(|(n, _)| n == &param) {
                    return Err(Error::new(self.span(start), "duplicate parameter"));
                }
                self.expect(":")?;
                params.push((param, self.ty()?));
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        self.expect("->")?;
        let result = self.ty()?;
        let mut needs = Vec::new();
        if self.eat("needs") {
            loop {
                let effect = match self.peek() {
                    "Output" => Effect::Output,
                    "Alloc" => Effect::Alloc,
                    _ => return Err(self.error("unsupported effect")),
                };
                if needs.contains(&effect) {
                    return Err(self.error("duplicate effect"));
                }
                needs.push(effect);
                self.pos += 1;
                if !self.eat(",") {
                    break;
                }
            }
        }
        Ok(Signature {
            name,
            span: self.span(start),
            params,
            result,
            needs,
        })
    }
    fn block(&mut self) -> Result<Vec<Stmt>> {
        self.expect("{")?;
        let mut stmts = Vec::new();
        while !self.eat("}") {
            let start = self.start();
            let kind = if self.eat("let") {
                let mutable = self.eat("mut");
                let name = self.name()?;
                self.expect("=")?;
                Statement::Let(name, mutable, self.expr(0)?)
            } else if self.eat("return") {
                Statement::Return(self.expr(0)?)
            } else if self.eat("if") {
                Statement::If(self.expr(0)?, self.block()?)
            } else if self.eat("while") {
                Statement::While(self.expr(0)?, self.block()?)
            } else if self
                .tokens
                .get(self.pos + 1)
                .is_some_and(|t| t.text == "+=")
            {
                let name = self.name()?;
                self.expect("+=")?;
                Statement::Increment(name, self.expr(0)?)
            } else {
                let discarded = self.eat("discard");
                Statement::Eval(self.expr(0)?, discarded)
            };
            stmts.push(Stmt {
                kind,
                span: self.span(start),
            });
        }
        Ok(stmts)
    }
    fn arguments(&mut self) -> Result<Vec<Expr>> {
        self.expect("(")?;
        let mut args = Vec::new();
        if !self.eat(")") {
            loop {
                args.push(self.expr(0)?);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(args)
    }
    fn expr(&mut self, min: u8) -> Result<Expr> {
        let start = self.start();
        let token = self.peek();
        let kind = if self.eat("!") {
            Kind::Not(Box::new(self.expr(4)?))
        } else if self.eat("(") {
            if self.eat(")") {
                Kind::Constant(0, Ty::Unit)
            } else {
                let inner = self.expr(0)?;
                self.expect(")")?;
                inner.kind
            }
        } else if self.eat("true") || self.eat("false") {
            Kind::Constant(usize::from(token == "true"), Ty::Bool)
        } else if token.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            let n = token
                .parse()
                .map_err(|_| self.error("expected a decimal usize that fits the target"))?;
            self.pos += 1;
            Kind::Constant(n, Ty::Usize)
        } else if self.eat("Output") {
            self.expect(".")?;
            self.expect("line")?;
            Kind::Call("Output.line".into(), self.arguments()?)
        } else if self.eat("Ok") {
            Kind::Call("Ok".into(), self.arguments()?)
        } else {
            let name = self.name()?;
            if self.peek() == "(" {
                Kind::Call(name, self.arguments()?)
            } else {
                Kind::Name(name)
            }
        };
        let mut expr = Expr {
            kind,
            span: self.span(start),
        };
        loop {
            let kind = if self.eat(".") {
                self.expect("len")?;
                self.expect("(")?;
                self.expect(")")?;
                Kind::Len(Box::new(expr))
            } else if self.eat("[") {
                let index = self.expr(0)?;
                self.expect("]")?;
                Kind::Index(Box::new(expr), Box::new(index))
            } else if self.eat("?") {
                Kind::Try(Box::new(expr), self.tokens[self.pos - 1].span.clone())
            } else {
                let (prec, op) = match self.peek() {
                    "&&" => (1, None),
                    "==" => (2, Some(Binary::Eq)),
                    "!=" => (2, Some(Binary::Ne)),
                    "<" => (2, Some(Binary::Lt)),
                    "<=" => (2, Some(Binary::Le)),
                    ">" => (2, Some(Binary::Gt)),
                    ">=" => (2, Some(Binary::Ge)),
                    "+" => (3, Some(Binary::Add)),
                    "-" => (3, Some(Binary::Sub)),
                    _ => break,
                };
                if prec < min {
                    break;
                }
                self.pos += 1;
                let rhs = Box::new(self.expr(prec + 1)?);
                match op {
                    Some(op) => Kind::Binary(op, Box::new(expr), rhs),
                    None => Kind::And(Box::new(expr), rhs),
                }
            };
            expr = Expr {
                kind,
                span: self.span(start),
            };
        }
        Ok(expr)
    }
}
