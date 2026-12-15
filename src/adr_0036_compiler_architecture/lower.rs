use crate::syntax::{Expr, Kind, Statement, Stmt};
use crate::{
    data::*,
    diagnostic::{Error, Result},
    discard,
    effects::{Call, Definitions, Effect, Installation, Provider},
    explicit, recover,
};
use la_arena::Arena;
use std::collections::HashMap;

struct Builder<'a> {
    defs: &'a Definitions,
    active: Vec<(Effect, usize)>,
    signatures: &'a [Signature],
    function: &'a Signature,
    names: HashMap<String, (LocalId, bool)>,
    body: Body,
    current: BlockId,
}

pub fn lower(
    defs: &Definitions,
    signatures: &[Signature],
    index: usize,
    tree: &[Stmt],
) -> Result<Body> {
    let function = &signatures[index];
    let mut blocks = Arena::new();
    let entry = blocks.alloc(Block {
        instructions: vec![],
        exit: Exit::Return(None),
        span: function.span.clone(),
    });
    let mut b = Builder {
        defs,
        active: Vec::new(),
        signatures,
        function,
        names: HashMap::new(),
        body: Body {
            installations: Vec::new(),
            entry,
            locals: Arena::new(),
            blocks,
        },
        current: entry,
    };
    for (name, ty) in &function.params {
        let local = b.local(*ty);
        b.names.insert(name.clone(), (local, false));
    }
    let returned = b.statements(tree, true)?;
    if !returned && function.result != Ty::Unit {
        return Err(Error::new(
            function.span.clone(),
            format!("{} must return {}", function.name, function.result.name()),
        ));
    }
    Ok(b.body)
}

impl Builder<'_> {
    fn local(&mut self, ty: Ty) -> LocalId {
        self.body.locals.alloc(Local(ty))
    }
    fn ty(&self, id: LocalId) -> Ty {
        self.body.locals[id].0
    }
    fn new_block(&mut self, span: &Span) -> BlockId {
        self.body.blocks.alloc(Block {
            instructions: vec![],
            exit: Exit::Return(None),
            span: span.clone(),
        })
    }
    fn exit(&mut self, exit: Exit, span: &Span) {
        let block = &mut self.body.blocks[self.current];
        block.exit = exit;
        block.span = span.clone();
    }
    fn assign(&mut self, dest: LocalId, op: Op, span: &Span) {
        self.body.blocks[self.current]
            .instructions
            .push(Instruction {
                dest,
                op,
                span: span.clone(),
            });
    }
    fn emit(&mut self, ty: Ty, op: Op, span: &Span) -> LocalId {
        let id = self.local(ty);
        self.assign(id, op, span);
        id
    }
    fn lookup(&self, name: &str, span: &Span) -> Result<(LocalId, bool)> {
        self.names
            .get(name)
            .copied()
            .ok_or_else(|| Error::new(span.clone(), format!("unknown variable `{name}`")))
    }
    fn expect(&mut self, expr: &Expr, ty: Ty) -> Result<LocalId> {
        let id = self.expr_with_type(expr, Some(ty))?;
        let actual = self.ty(id);
        if ty != actual {
            return Err(Error::new(
                expr.span.clone(),
                format!("expected {}, found {}", ty.name(), actual.name()),
            ));
        }
        Ok(id)
    }
    fn statements(&mut self, stmts: &[Stmt], top: bool) -> Result<bool> {
        let mut bindings = Vec::new();
        let mut returned = false;
        for s in stmts {
            if returned {
                return Err(Error::new(s.span.clone(), "unreachable after return"));
            }
            match &s.kind {
                Statement::Let(name, mutable, value) => {
                    super::resolve::binding(self.defs, name, &s.span)?;
                    if self.names.contains_key(name) {
                        return Err(Error::new(s.span.clone(), "shadowing is unsupported"));
                    }
                    let src = self.expr(value)?;
                    if *mutable && self.ty(src) != Ty::Usize {
                        return Err(Error::new(
                            s.span.clone(),
                            "only usize counters may be mutable",
                        ));
                    }
                    let dest = self.emit(self.ty(src), Op::Copy(src), &s.span);
                    self.names.insert(name.clone(), (dest, *mutable));
                    bindings.push(name);
                }
                Statement::Increment(name, expr) => {
                    let (dest, mutable) = self.lookup(name, &s.span)?;
                    if !mutable {
                        return Err(Error::new(
                            s.span.clone(),
                            "cannot increment an immutable binding",
                        ));
                    }
                    let step = self.expect(expr, Ty::Usize)?;
                    self.assign(dest, Op::Binary(Binary::Add, dest, step), &s.span);
                }
                Statement::If(cond, body) | Statement::While(cond, body) => {
                    let is_loop = matches!(s.kind, Statement::While(..));
                    let head = if is_loop {
                        let head = self.new_block(&cond.span);
                        self.exit(Exit::Jump(head), &cond.span);
                        self.current = head;
                        Some(head)
                    } else {
                        None
                    };
                    let test = self.expect(cond, Ty::Bool)?;
                    let yes = self.new_block(&cond.span);
                    let no = self.new_block(&cond.span);
                    self.exit(Exit::Branch { test, yes, no }, &cond.span);
                    self.current = yes;
                    if !self.statements(body, false)? {
                        if is_loop {
                            crate::termination::progress(body, &self.names, cond.span.clone())?;
                        }
                        self.exit(Exit::Jump(head.unwrap_or(no)), &s.span);
                    }
                    self.current = no;
                }
                Statement::Eval(expr, discarded) => {
                    let id = self.expr(expr)?;
                    discard::check_statement(self.ty(id), *discarded, s.span.clone())?;
                }
                Statement::Tail(expr) if !top => {
                    let id = self.expr(expr)?;
                    discard::check_statement(self.ty(id), false, expr.span.clone())?;
                }
                Statement::Return(expr) | Statement::Tail(expr) => {
                    let id = self.expr_with_type(expr, Some(self.function.result))?;
                    let actual = self.ty(id);
                    if actual != self.function.result {
                        return Err(Error::new(
                            expr.span.clone(),
                            format!(
                                "expected {}, found {}",
                                self.function.result.name(),
                                actual.name()
                            ),
                        )
                        .related(self.function.span.clone(), "declared return type"));
                    }
                    self.exit(Exit::Return(Some(id)), &s.span);
                    returned = true;
                }
            }
        }
        for name in bindings {
            self.names.remove(name);
        }
        Ok(returned)
    }

    fn expr(&mut self, expr: &Expr) -> Result<LocalId> {
        self.expr_with_type(expr, None)
    }

    fn expr_with_type(&mut self, expr: &Expr, expected: Option<Ty>) -> Result<LocalId> {
        let span = &expr.span;
        let (ty, op) = match &expr.kind {
            Kind::Constant(value, ty) => (*ty, Op::Constant(*value)),
            Kind::Name(name) => return Ok(self.lookup(name, span)?.0),
            Kind::Handle(inner, handler, site) => {
                let Some(h) = self.defs.handlers.iter().find(|h| h.name == *handler) else {
                    return Err(Error::new(
                        site.clone(),
                        format!("unknown handler `{handler}`"),
                    ));
                };
                // Methods use the enclosing providers, before this installation.
                let methods = h
                    .methods
                    .iter()
                    .map(|&function| {
                        let method = &self.signatures[function];
                        let providers = self.require(&method.needs, site, &method.name)?;
                        Ok(Call {
                            function,
                            providers,
                        })
                    })
                    .collect::<Result<_>>()?;
                let slot = self.body.installations.len();
                self.body.installations.push(Installation {
                    methods,
                    span: site.clone(),
                });
                self.active.push((h.effect, slot));
                let result = self.expr_with_type(inner, expected);
                self.active.pop();
                return result;
            }
            Kind::Method(receiver, name, args) => {
                if let Kind::Name(service) = &receiver.kind
                    && let Some(effect) = self.defs.effect(service)
                {
                    self.request(effect, name, args, span)?
                } else if name == "len" && args.is_empty() {
                    (Ty::Usize, Op::Len(self.expect(receiver, Ty::Bytes)?))
                } else {
                    return Err(Error::new(span.clone(), format!("unknown method `{name}`")));
                }
            }
            Kind::Member(..) => return Err(Error::new(span.clone(), "expected an operation call")),
            Kind::Index(bytes, index) => (
                Ty::U8,
                Op::Index(
                    self.expect(bytes, Ty::Bytes)?,
                    self.expect(index, Ty::Usize)?,
                ),
            ),
            Kind::Not(value) => (Ty::Bool, Op::Not(self.expect(value, Ty::Bool)?)),
            Kind::Binary(op, a, b) => {
                let left = self.expr(a)?;
                let input = self.ty(left);
                let output = match (op, input) {
                    (Binary::Add | Binary::Sub, Ty::Usize) => Ty::Usize,
                    (Binary::Eq | Binary::Ne, Ty::Bool | Ty::U8 | Ty::Usize) => Ty::Bool,
                    (Binary::Lt | Binary::Le | Binary::Ge | Binary::Gt, Ty::Usize) => Ty::Bool,
                    _ => {
                        return Err(Error::new(
                            span.clone(),
                            format!("operator does not accept {}", input.name()),
                        ));
                    }
                };
                let right = self.expect(b, input)?;
                (output, Op::Binary(*op, left, right))
            }
            Kind::And(a, b) => {
                let test = self.expect(a, Ty::Bool)?;
                let result = self.emit(Ty::Bool, Op::Copy(test), &a.span);
                let yes = self.new_block(&b.span);
                let no = self.new_block(span);
                self.exit(Exit::Branch { test, yes, no }, &a.span);
                self.current = yes;
                let rhs = self.expect(b, Ty::Bool)?;
                self.assign(result, Op::Copy(rhs), &b.span);
                self.exit(Exit::Jump(no), &b.span);
                self.current = no;
                return Ok(result);
            }
            Kind::Try(inner, question) => {
                let result = self.expr(inner)?;
                let ty = recover::success_type(self.ty(result), self.function, question.clone())?;
                let dest = self.local(ty);
                let success = self.new_block(span);
                self.exit(
                    Exit::Propagate {
                        result,
                        dest,
                        success,
                    },
                    question,
                );
                self.current = success;
                return Ok(dest);
            }
            Kind::Call(name, args) if name == "Err" => {
                let [arg] = args.as_slice() else {
                    return Err(Error::new(span.clone(), "Err expects one argument"));
                };
                let Some(ty @ (Ty::ReportResult | Ty::WriteResult)) = expected else {
                    return Err(Error::new(
                        span.clone(),
                        "Err requires an expected Result type",
                    ));
                };
                if !matches!(&arg.kind, Kind::Member(receiver, variant)
                    if matches!(&receiver.kind, Kind::Name(n) if n == "WriteError")
                        && variant == "BrokenPipe")
                {
                    return Err(Error::new(
                        arg.span.clone(),
                        "expected WriteError.BrokenPipe",
                    ));
                }
                (ty, Op::BrokenPipe)
            }
            Kind::Call(name, args) => self.call(name, args, span)?,
        };
        Ok(self.emit(ty, op, span))
    }

    fn require(&self, effects: &[Effect], site: &Span, operation: &str) -> Result<Vec<Provider>> {
        explicit::require(
            self.defs,
            self.function,
            &self.active,
            effects,
            site,
            operation,
        )
    }

    fn arguments(
        &mut self,
        name: &str,
        callee: &Signature,
        args: &[Expr],
        span: &Span,
    ) -> Result<Vec<LocalId>> {
        if args.len() != callee.params.len() {
            let count = callee.params.len();
            let noun = if count == 1 { "argument" } else { "arguments" };
            return Err(Error::new(
                span.clone(),
                format!("{name} expects {count} {noun}, got {}", args.len()),
            ));
        }
        args.iter()
            .zip(&callee.params)
            .map(|(arg, (_, ty))| self.expect(arg, *ty))
            .collect()
    }

    fn request(
        &mut self,
        effect: Effect,
        member: &str,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let name = format!("{}.{member}", self.defs.name(effect));
        if effect == Effect::Stdout && member == "line" {
            let [arg] = args else {
                return Err(Error::new(span.clone(), "Stdout.line expects one argument"));
            };
            self.require(&[effect], span, &name)?;
            return Ok((Ty::WriteResult, Op::Write(self.expect(arg, Ty::Bytes)?)));
        }
        let Effect::User(id) = effect else {
            return Err(Error::new(
                span.clone(),
                format!("unknown operation `{name}`"),
            ));
        };
        let Some((slot, op)) = self.defs.services[id]
            .operations
            .iter()
            .enumerate()
            .find(|(_, op)| op.name == member)
        else {
            return Err(Error::new(
                span.clone(),
                format!("unknown operation `{name}`"),
            ));
        };
        let provider = self.require(&[effect], span, &name)?[0];
        let values = self.arguments(&name, op, args, span)?;
        Ok((
            op.result,
            Op::Call(Target::Operation { provider, slot }, values),
        ))
    }

    fn call(&mut self, name: &str, args: &[Expr], span: &Span) -> Result<(Ty, Op)> {
        if name == "Ok" {
            let [arg] = args else {
                return Err(Error::new(
                    span.clone(),
                    format!("{name} expects one argument"),
                ));
            };
            let value = self.expr(arg)?;
            let ty = match self.ty(value) {
                Ty::Unit => Ty::WriteResult,
                Ty::Bool => Ty::ReportResult,
                _ => {
                    return Err(Error::new(
                        span.clone(),
                        "Ok expects Unit or Bool in this subset",
                    ));
                }
            };
            return Ok((ty, Op::Ok(value)));
        }
        let (function, callee) = self
            .signatures
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == name)
            .ok_or_else(|| Error::new(span.clone(), format!("unknown function `{name}`")))?;
        let providers = self.require(&callee.needs, span, name)?;
        let values = self.arguments(name, callee, args, span)?;
        Ok((
            callee.result,
            Op::Call(
                Target::Function(Call {
                    function,
                    providers,
                }),
                values,
            ),
        ))
    }
}
