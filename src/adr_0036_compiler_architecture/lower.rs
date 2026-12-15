use crate::syntax::{Expr, Initializer, Kind, Statement, Stmt};
use crate::{
    data::*,
    diagnostic::{Error, Result},
    discard,
    effects::{Call, Definitions, Effect, Installation, Provider},
    explicit,
    ownership::{Access, Loan},
    recover, stateful,
};
use la_arena::Arena;
use std::collections::HashMap;

struct Builder<'a> {
    defs: &'a Definitions,
    active: Vec<(Effect, usize)>,
    loans: Vec<Loan>,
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
        loans: Vec::new(),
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
    for (name, ty) in &function.captures {
        let local = b.local(*ty);
        b.names.insert(name.clone(), (local, true));
    }
    for (name, ty) in &function.params {
        let local = b.local(*ty);
        b.names.insert(name.clone(), (local, *ty == Ty::ByteArray));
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
        self.access(name, span, Access::Shared)
    }
    fn access(&self, name: &str, span: &Span, access: Access) -> Result<(LocalId, bool)> {
        let binding = self
            .names
            .get(name)
            .copied()
            .ok_or_else(|| Error::new(span.clone(), format!("unknown variable `{name}`")))?;
        crate::ownership::check(&self.loans, binding.0, access, name, span)?;
        stateful::check_access(&self.body, &self.active, binding.0, name, span)?;
        Ok(binding)
    }
    fn bytes(&mut self, expr: &Expr) -> Result<LocalId> {
        if let Kind::Name(name) = &expr.kind {
            let (id, _) = self.lookup(name, &expr.span)?;
            if self.ty(id) == Ty::ByteArray {
                return Ok(id);
            }
        }
        self.expect(expr, Ty::Bytes)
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
                Statement::Let(name, mutable, init) => {
                    super::resolve::binding(self.defs, name, &s.span)?;
                    if self.names.contains_key(name) {
                        return Err(Error::new(s.span.clone(), "shadowing is unsupported"));
                    }
                    let dest = match init {
                        Initializer::Value(value) => {
                            let src = self.expr(value)?;
                            if *mutable && !matches!(self.ty(src), Ty::Usize | Ty::Bool) {
                                return Err(Error::new(
                                    s.span.clone(),
                                    "only usize counters, Bool and byte arrays may be mutable",
                                ));
                            }
                            self.emit(self.ty(src), Op::Copy(src), &s.span)
                        }
                        Initializer::Array(byte, size) => {
                            if *size > 1024 * 1024 {
                                return Err(Error::new(
                                    s.span.clone(),
                                    "interpreter supports local arrays up to 1 MiB",
                                ));
                            }
                            self.emit(Ty::ByteArray, Op::Array(*byte, *size), &s.span)
                        }
                    };
                    self.names.insert(name.clone(), (dest, *mutable));
                    bindings.push(name);
                }
                Statement::Store(place, rhs) => {
                    if let Kind::Name(name) = &place.kind {
                        let (id, mutable) = self.lookup(name, &place.span)?;
                        if !mutable
                            || !matches!(self.ty(id), Ty::Bool | Ty::Usize)
                            || self.function.captures.iter().any(|(n, _)| name == n)
                        {
                            return Err(Error::new(
                                place.span.clone(),
                                "assignment requires a mutable local counter or Bool",
                            ));
                        }
                        let value = self.expect(rhs, self.ty(id))?;
                        self.assign(id, Op::Copy(value), &s.span);
                        continue;
                    }
                    let Kind::Index(array, index) = &place.kind else {
                        return Err(Error::new(
                            place.span.clone(),
                            "expected an indexed byte array",
                        ));
                    };
                    let Kind::Name(name) = &array.kind else {
                        return Err(Error::new(
                            array.span.clone(),
                            "expected a local byte array",
                        ));
                    };
                    let (id, mutable) = self.lookup(name, &array.span)?;
                    if !mutable || self.ty(id) != Ty::ByteArray {
                        return Err(Error::new(
                            array.span.clone(),
                            "expected a mutable byte array",
                        ));
                    }
                    let index = self.expect(index, Ty::Usize)?;
                    let value = self.expect(rhs, Ty::U8)?;
                    self.emit(Ty::Unit, Op::Store(id, index, value), &place.span);
                }
                Statement::Increment(name, expr) => {
                    let (dest, mutable) = self.lookup(name, &s.span)?;
                    if !mutable {
                        return Err(Error::new(
                            s.span.clone(),
                            "cannot increment an immutable binding",
                        ));
                    }
                    if self.ty(dest) != Ty::Usize {
                        return Err(Error::new(s.span.clone(), "expected a usize counter"));
                    }
                    let step = self.expect(expr, Ty::Usize)?;
                    self.assign(dest, Op::Binary(Binary::Add, dest, step), &s.span);
                }
                Statement::Loop(body) => {
                    let head = self.new_block(&s.span);
                    self.exit(Exit::Jump(head), &s.span);
                    self.current = head;
                    if !self.statements(body, false)? {
                        crate::termination::stream_loop(
                            &self.body,
                            head,
                            self.signatures,
                            &s.span,
                        )?;
                        self.require(&[Effect::Stall], &s.span, "stream loop")?;
                        self.exit(Exit::Jump(head), &s.span);
                    }
                    returned = true;
                }
                Statement::If(cond, body, _) | Statement::While(cond, body) => {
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
                    let yes_returns = self.statements(body, false)?;
                    let join = match &s.kind {
                        Statement::If(_, _, other) if !other.is_empty() => self.new_block(&s.span),
                        _ => no,
                    };
                    if !yes_returns {
                        if is_loop {
                            crate::termination::progress(body, &self.names, cond.span.clone())?;
                        }
                        self.exit(Exit::Jump(head.unwrap_or(join)), &s.span);
                    }
                    self.current = no;
                    if let Statement::If(_, _, other) = &s.kind
                        && !other.is_empty()
                    {
                        let no_returns = self.statements(other, false)?;
                        if !no_returns {
                            self.exit(Exit::Jump(join), &s.span);
                        }
                        returned = yes_returns && no_returns;
                        self.current = join;
                    }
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
                    if let Some(index) = self.function.read_bound {
                        let into = self.names[&self.function.params[index].0].0;
                        self.emit(Ty::Unit, Op::CheckRead(id, into), &expr.span);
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
            Kind::Borrow(_) | Kind::Slice(..) => {
                return Err(Error::new(
                    span.clone(),
                    "a byte borrow must be a direct call argument",
                ));
            }
            Kind::Constant(value, ty) => (*ty, Op::Constant(*value)),
            Kind::Name(name) => {
                let (id, mutable) = self.lookup(name, span)?;
                if self.ty(id) == Ty::ByteArray {
                    return Err(Error::new(
                        span.clone(),
                        "cannot copy a byte array, index it or borrow it as handler state",
                    ));
                }
                // A later argument can install a handler that changes this counter.
                if !mutable {
                    return Ok(id);
                }
                (self.ty(id), Op::Copy(id))
            }
            Kind::Handle(inner, handler, args, site) => {
                let Some(h) = self.defs.handlers.iter().find(|h| h.name == *handler) else {
                    return Err(Error::new(
                        site.clone(),
                        format!("unknown handler `{handler}`"),
                    ));
                };
                let captures = stateful::bind(h, args, site, &self.body, |name, span| {
                    self.access(name, span, Access::Exclusive)
                })?;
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
                    captures: captures.clone(),
                    methods,
                    span: site.clone(),
                });
                self.active.push((h.effect, slot));
                let result = self.expr_with_type(inner, expected);
                self.active.pop();
                for id in captures {
                    if self.ty(id) == Ty::Usize {
                        self.assign(id, Op::ForgetCounter, site);
                    }
                }
                return result;
            }
            Kind::Method(receiver, name, args) => {
                if let Kind::Name(service) = &receiver.kind
                    && let Some(effect) = self.defs.effect(service)
                {
                    self.request(effect, name, args, span)?
                } else if name == "len" && args.is_empty() {
                    (Ty::Usize, Op::Len(self.bytes(receiver)?))
                } else {
                    return Err(Error::new(span.clone(), format!("unknown method `{name}`")));
                }
            }
            Kind::Member(..) => return Err(Error::new(span.clone(), "expected an operation call")),
            Kind::Index(bytes, index) => (
                Ty::U8,
                Op::Index(self.bytes(bytes)?, self.expect(index, Ty::Usize)?),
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
                let Some(
                    ty @ (Ty::ReportResult | Ty::WriteResult | Ty::ReadResult | Ty::SearchResult),
                ) = expected
                else {
                    return Err(Error::new(
                        span.clone(),
                        "Err requires an expected Result type",
                    ));
                };
                let (family, variant) = match &arg.kind {
                    Kind::Member(receiver, variant) => match &receiver.kind {
                        Kind::Name(name) => (name.as_str(), variant.as_str()),
                        _ => ("", ""),
                    },
                    _ => ("", ""),
                };
                use crate::stream::Failure;
                use std::io::ErrorKind;
                let failure = match (family, variant, ty) {
                    (
                        "WriteError",
                        "BrokenPipe",
                        Ty::WriteResult | Ty::ReportResult | Ty::SearchResult,
                    ) => Failure::Write(ErrorKind::BrokenPipe),
                    (
                        "WriteError",
                        "Full",
                        Ty::WriteResult | Ty::ReportResult | Ty::SearchResult,
                    ) => Failure::Write(ErrorKind::StorageFull),
                    ("ReadError", "Failed", Ty::ReadResult | Ty::SearchResult) => {
                        Failure::Read(ErrorKind::Other)
                    }
                    ("ReadError", "LineTooLong", Ty::ReadResult | Ty::SearchResult) => {
                        Failure::LineTooLong
                    }
                    _ => {
                        return Err(Error::new(
                            arg.span.clone(),
                            format!("invalid error for {}", ty.name()),
                        ));
                    }
                };
                (ty, Op::Failure(failure))
            }
            Kind::Call(name, args) => self.call(name, args, span, expected)?,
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
        let start = self.loans.len();
        let mut values = Vec::new();
        for (arg, (_, ty)) in args.iter().zip(&callee.params) {
            if matches!(arg.kind, Kind::Slice(..)) && callee.result == Ty::Bytes {
                return Err(Error::new(
                    arg.span.clone(),
                    "borrowed slice could escape through the result",
                ));
            }
            values.push(self.argument(arg, *ty)?);
        }
        self.loans.truncate(start);
        Ok(values)
    }

    fn argument(&mut self, arg: &Expr, ty: Ty) -> Result<LocalId> {
        let span = &arg.span;
        match (&arg.kind, ty) {
            (Kind::Borrow(name), Ty::ByteArray) => {
                let (id, mutable) = self.access(name, span, Access::Exclusive)?;
                if !mutable || self.ty(id) != Ty::ByteArray {
                    return Err(Error::new(span.clone(), "expected a mutable byte array"));
                }
                self.loans.push(Loan {
                    array: id,
                    access: Access::Exclusive,
                    span: span.clone(),
                });
                Ok(id)
            }
            (_, Ty::ByteArray) => Err(Error::new(span.clone(), "expected `&mut` and a byte array")),
            (Kind::Slice(name, start, end), Ty::Bytes) => {
                let (array, _) = self.lookup(name, span)?;
                if self.ty(array) != Ty::ByteArray {
                    return Err(Error::new(span.clone(), "expected a byte array"));
                }
                let start = self.expect(start, Ty::Usize)?;
                let end = self.expect(end, Ty::Usize)?;
                self.loans.push(Loan {
                    array,
                    access: Access::Shared,
                    span: span.clone(),
                });
                Ok(self.emit(Ty::Bytes, Op::Slice(array, start, end), span))
            }
            _ => self.expect(arg, ty),
        }
    }

    fn request(
        &mut self,
        effect: Effect,
        member: &str,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let name = format!("{}.{member}", self.defs.name(effect));
        if matches!(
            (effect, member),
            (Effect::Stdin, "read") | (Effect::Stdout, "line")
        ) {
            let [arg] = args else {
                return Err(Error::new(
                    span.clone(),
                    format!("{name} expects one argument"),
                ));
            };
            self.require(&[effect], span, &name)?;
            let start = self.loans.len();
            let op = if effect == Effect::Stdin {
                (Ty::ReadResult, Op::Read(self.argument(arg, Ty::ByteArray)?))
            } else {
                (Ty::WriteResult, Op::Write(self.argument(arg, Ty::Bytes)?))
            };
            self.loans.truncate(start);
            return Ok(op);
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
        let bound = op.read_bound.map(|i| values[i]);
        Ok((
            op.result,
            Op::Call(Target::Operation { provider, slot }, values, bound),
        ))
    }

    fn call(
        &mut self,
        name: &str,
        args: &[Expr],
        span: &Span,
        expected: Option<Ty>,
    ) -> Result<(Ty, Op)> {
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
                Ty::Bool if expected == Some(Ty::SearchResult) => Ty::SearchResult,
                Ty::Bool => Ty::ReportResult,
                Ty::Usize => Ty::ReadResult,
                _ => {
                    return Err(Error::new(
                        span.clone(),
                        "Ok expects Unit, Bool or usize in this subset",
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
        let bound = callee.read_bound.map(|i| values[i]);
        Ok((
            callee.result,
            Op::Call(
                Target::Function(Call {
                    function,
                    providers,
                }),
                values,
                bound,
            ),
        ))
    }
}
