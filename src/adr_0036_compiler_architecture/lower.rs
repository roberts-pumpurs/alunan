mod append;
mod arenas;
mod buffers;
mod bytes;
mod callbacks;
mod errors;
mod generics;
pub(super) use generics::Specialization;
mod raises;
mod records;
mod rust;
mod slices;
mod traits;
use crate::adr_0050_explicit_propagation::Route;
use crate::{adr_0016_typed_blocks::Attempt, defer::Timing};
mod matching;
use crate::comptime::Input;
use crate::lint::{ByteStore, Fact, Operand};
use crate::syntax::lexer::{Token, tokens};
use crate::syntax::{Branch, Expr, Kind, Statement, Stmt};
use crate::{
    data::*,
    diagnostic::{Error, Result},
    discard,
    effects::{Call, Definitions, Effect, Installation, Provider, Service},
    explicit,
    ownership::{Access, Loan},
    recover, stateful,
};
use la_arena::Arena;
use std::collections::HashMap;

#[derive(Clone, Copy)]
enum BlockKind {
    ReturnArm,
    Function,
    Statement,
    Value(Option<Ty>),
    Attempt(Ty),
}

#[derive(Clone, Copy)]
enum CursorStep {
    Concrete(usize, LocalId),
    Generic,
}

impl Signature {
    fn has_only_mut_self(&self) -> bool {
        matches!(self.params.as_slice(), [(_, Ty::SelfRef(_, Some(_)))])
    }

    // Only ordinary arguments occupy value slots. Keep source positions
    // for diagnostics and allocator substitutions.
    fn argument_at<'a>(
        &self,
        receiver: Option<&'a Expr>,
        args: &'a [Expr],
        index: usize,
    ) -> &'a Expr {
        let position = self.argument_position(index);
        match receiver {
            Some(receiver) if position == 0 => receiver,
            Some(_) => &args[position - 1],
            None => &args[position],
        }
    }
}

pub(super) enum PendingBody {
    Library(Vec<Stmt>),
    Generic(Specialization),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldAllocator {
    Named(usize),
    Hidden(LocalId, usize),
}

struct Builder<'a> {
    source: Option<&'a str>,
    lints: Option<&'a mut Vec<Fact>>,
    suspension_sites: Option<&'a mut Vec<Span>>,
    lint_statement: usize,
    lint_line: Option<(Span, LineOutput)>,
    match_gaps: Vec<(Span, i128)>,
    required: Vec<(Effect, Span)>,
    directory_callbacks: Vec<(usize, Vec<Ty>)>,
    pending: Vec<(Signature, PendingBody)>,
    pending_services: Vec<Service>,
    instance: &'a super::resolve::instances::Instance,
    defs: &'a Definitions,
    active: Vec<(Effect, usize)>,
    held: crate::adr_0023_mixed_field_borrows::Held,
    selections: la_arena::ArenaMap<LocalId, std::collections::BTreeSet<Place>>,
    loans: Vec<Loan>,
    releases: Vec<crate::defer::Release>,
    signatures: &'a [Signature],
    function: &'a Signature,
    file_parameters: Vec<crate::adr_0031_grant_identity::Parameter>,
    brands: Vec<String>,
    policy_values: HashMap<String, LocalId>,
    names: HashMap<String, (LocalId, bool)>,
    body: Body,
    current: BlockId,
    attempt: Option<Attempt>,
    loop_exit: Option<(BlockId, usize)>,
    cursor_loops: Vec<(usize, crate::termination::CursorLoop)>,
    stream_loops: Vec<(BlockId, Span)>,
}

pub struct Lowered {
    pub match_gaps: Vec<(Span, i128)>,
    pub required: Vec<(Effect, Span)>,
    pub directory_callbacks: Vec<(usize, Vec<Ty>)>,
    pub(super) pending: Vec<(Signature, PendingBody)>,
    pub(super) pending_services: Vec<Service>,
    pub body: Body,
    pub cursor_loops: Vec<(usize, crate::termination::CursorLoop)>,
    pub stream_loops: Vec<(BlockId, Span)>,
}

pub fn lower(
    defs: &Definitions,
    signatures: &[Signature],
    index: usize,
    tree: &[Stmt],
    instance: &super::resolve::instances::Instance,
    diagnostics: Option<&mut super::Diagnostics<'_>>,
) -> Result<Lowered> {
    let function = &signatures[index];
    let (source, lints, suspension_sites) = match diagnostics {
        Some(d) => (
            Some(d.sources.text.as_str()),
            d.lints.as_deref_mut().filter(|_| {
                instance.source == index && defs.aliases.visibility.root_source(&function.span)
            }),
            d.suspension_sites.as_deref_mut(),
        ),
        None => (None, None, None),
    };
    let mut blocks = Arena::new();
    let mut sites = Sites::default();
    let entry = blocks.alloc(Block {
        instructions: vec![],
        exit: Exit::Return(None),
        site: sites.record(&function.span),
    });
    let mut b = Builder {
        source,
        lints,
        suspension_sites,
        lint_statement: function.span.start,
        lint_line: None,
        match_gaps: vec![],
        required: vec![],
        directory_callbacks: vec![],
        pending: vec![],
        pending_services: vec![],
        instance,
        defs,
        active: Vec::new(),
        held: Default::default(),
        selections: Default::default(),
        loans: Vec::new(),
        releases: Vec::new(),
        signatures,
        function,
        brands: function.brands.clone(),
        file_parameters: function.file_parameters.clone(),
        policy_values: HashMap::new(),
        names: HashMap::new(),
        body: Body {
            sites,
            cleanup_exits: vec![],
            held: Default::default(),
            binding_sites: Default::default(),
            limit_sites: Default::default(),
            directory_sites: Default::default(),
            slice_parents: Default::default(),
            success_enums: Default::default(),
            event_loops: Default::default(),
            borrowed_buffers: Default::default(),
            installations: Vec::new(),
            entry,
            locals: Arena::new(),
            blocks,
        },
        current: entry,
        attempt: None,
        loop_exit: None,
        cursor_loops: vec![],
        stream_loops: vec![],
    };
    for (name, ty) in &function.captures {
        let local = b.local(*ty);
        b.names
            .insert(name.clone(), (local, !matches!(ty, Ty::SelfRef(_, None))));
    }
    if let (Some(text), Some(header)) = (source, &function.capture_header) {
        let tokens = tokens(&text[header.clone()], &mut vec![]);
        let captures = tokens.windows(3).filter_map(|window| match window {
            [
                (start, _, end),
                (_, Token::Fixed(":"), _),
                (_, Token::Fixed("&"), _),
            ] => Some(header.start + start..header.start + end),
            _ => None,
        });
        for ((local, _), site) in b.body.locals.iter().zip(captures) {
            b.body.binding_sites.insert(local, site);
        }
    }
    let header = source.map(|text| tokens(&text[function.span.clone()], &mut vec![]));
    for (i, (name, ty)) in function.params.iter().enumerate() {
        let local = b.local(*ty);
        if let Some(tokens) = &header {
            let base = function.span.start;
            let pos = tokens.partition_point(|t| base + t.0 < function.parameter_type_starts[i]);
            // A typed parameter precedes its colon. A receiver starts at its type span.
            let binding = match &tokens[..pos] {
                [.., binding, (_, Token::Fixed(":"), _)] => Some(binding),
                _ => tokens[pos..]
                    .iter()
                    .find(|t| !matches!(t.1, Token::Fixed("&" | "mut"))),
            };
            if let Some((start, _, end)) = binding {
                b.body.binding_sites.insert(local, base + start..base + end);
            }
        }
        b.names.insert(
            name.clone(),
            (
                local,
                function.owners.get(&i).copied().unwrap_or(matches!(
                    ty,
                    Ty::ByteArray
                        | Ty::Buffer(_)
                        | Ty::Allocator(_)
                        | Ty::Arena
                        | Ty::AppendFile(_)
                )),
            ),
        );
    }
    if !function.limits.is_empty() {
        let params = function
            .params
            .iter()
            .map(|(name, _)| b.names[name].0)
            .collect::<Vec<_>>();
        for contract in &function.limits {
            b.emit(
                Ty::Unit,
                Op::AssumeLimit(params[contract.index], contract.bound.bind(&params)),
                &contract.site.declaration,
            );
        }
    }
    let (returned, _) = b.statements(tree, BlockKind::Function)?;
    if !returned && function.result == Ty::Never {
        return Err(Error::new(
            function.span.clone(),
            format!(
                "{} can fall through, but Never rules out a normal return",
                function.name
            ),
        ));
    }
    if !returned && function.result != Ty::Unit {
        return Err(Error::new(
            function.span.clone(),
            format!(
                "{} must return {}",
                function.name,
                function.result.name(&defs.aliases)
            ),
        ));
    }
    if !returned && function.can_raise() {
        let unit = b.emit(Ty::Unit, Op::Constant(0), &function.span);
        b.normal_return(unit, &function.span)?;
    }
    b.held.resolve(&mut b.body);
    Ok(Lowered {
        match_gaps: b.match_gaps,
        required: b.required,
        directory_callbacks: b.directory_callbacks,
        pending: b.pending,
        pending_services: b.pending_services,
        body: b.body,
        cursor_loops: b.cursor_loops,
        stream_loops: b.stream_loops,
    })
}

fn check_mutable_binding(ty: Ty, span: &Span) -> Result<()> {
    if ty.unsigned_bits().is_some()
        || matches!(
            ty,
            Ty::Bool
                | Ty::Enum(_)
                | Ty::Buffer(_)
                | Ty::OwnedFile(_)
                | Ty::RustOwner(_)
                | Ty::Record(_)
                | Ty::ResultPair(_)
                | Ty::Result(..)
        )
    {
        return Ok(());
    }
    Err(Error::new(
        span.clone(),
        "this type does not support mutable bindings",
    ))
}

impl Builder<'_> {
    fn binding(&self, name: &str, site: &Span) -> Result<()> {
        if self
            .function
            .policy
            .as_ref()
            .is_some_and(|p| p.name == name)
        {
            return Err(Error::new(
                site.clone(),
                format!("binding shadows policy parameter `{name}`"),
            ));
        }
        // Library locals have their own namespace. A caller can declare
        // an effect with the same spelling as a library parameter.
        if self.instance.library {
            return Ok(());
        }
        super::resolve::binding(self.defs, name, site)
    }

    fn pattern_sites(&mut self, names: &[String], pattern: Span) {
        if names.is_empty() {
            return;
        }
        let Some(text) = self.source else { return };
        let base = pattern.start;
        let tokens = tokens(&text[pattern], &mut vec![]);
        let first = tokens
            .iter()
            .rposition(|t| t.1 == Token::Fixed("("))
            .map_or(0, |i| i + 1);
        for (name, (start, _, end)) in names.iter().zip(tokens[first..].iter().step_by(2)) {
            if name != "_" {
                let id = self.names[name].0;
                self.body.binding_sites.insert(id, base + start..base + end);
            }
        }
    }

    fn let_site(&mut self, id: LocalId, prefix: Span, mutable: bool) {
        if let Some(text) = self.source {
            let base = prefix.start;
            let tokens = tokens(&text[prefix], &mut vec![]);
            let (start, _, end) = tokens[1 + usize::from(mutable)];
            self.body
                .binding_sites
                .entry(id)
                .or_insert(base + start..base + end);
        }
    }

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
            site: self.body.sites.record(span),
        })
    }
    fn exit(&mut self, exit: Exit, span: &Span) {
        let block = &mut self.body.blocks[self.current];
        block.exit = exit;
        block.site = self.body.sites.record(span);
    }
    fn bind_local(&mut self, src: LocalId, init: &Expr, span: &Span) -> LocalId {
        let ty = self.ty(src);
        if ty == Ty::Bytes {
            // Immutable names for one view share its predicate evidence.
            // Naming an older view still reads it, even if the new name
            // has no uses. The loan checker needs that site until erasure.
            if matches!(init.kind, Kind::Name(_)) {
                self.emit(Ty::Unit, Op::CheckLive(src), span);
            }
            return src;
        }
        self.emit(ty, Op::Copy(src), span)
    }

    fn bind_result(&mut self, dest: LocalId, src: LocalId, span: &Span) {
        let op = if matches!(self.ty(src), Ty::Buffer(_)) {
            Op::MoveBuffer(src)
        } else {
            Op::Copy(src)
        };
        self.assign(dest, op, span);
    }

    fn assign(&mut self, dest: LocalId, op: Op, span: &Span) {
        if matches!(self.ty(dest), Ty::Error(_) | Ty::BorrowedError(_))
            && match op {
                Op::Payload(_) => true,
                Op::Take(src) | Op::Copy(src) => self.body.success_enums.contains(&src),
                _ => false,
            }
        {
            self.body.success_enums.insert(dest);
        }
        if let Op::Copy(src) = op
            && matches!(
                self.ty(dest),
                Ty::SelectedField(..) | Ty::SelectedStorage(..)
            )
        {
            let places = self.selections[src].clone();
            self.selections.entry(dest).or_default().extend(places);
        }
        self.body.blocks[self.current]
            .instructions
            .push(Instruction {
                dest,
                op,
                site: self.body.sites.record(span),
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
    fn binding_info(&self, name: &str, span: &Span) -> Result<(LocalId, bool)> {
        let binding = self
            .names
            .get(name)
            .copied()
            .ok_or_else(|| Error::new(span.clone(), format!("unknown variable `{name}`")))?;
        stateful::check_access(&self.body, &self.active, binding.0, name, span)?;
        Ok(binding)
    }
    fn access(&self, name: &str, span: &Span, access: Access) -> Result<(LocalId, bool)> {
        let binding = self.binding_info(name, span)?;
        crate::ownership::check(
            &self.loans,
            Place::whole(self.held.root(binding.0)),
            access,
            name,
            span,
        )?;
        let mut current = binding.0;
        while let Some(&parent) = self.body.slice_parents.get(current) {
            crate::ownership::check(
                &self.loans,
                Place::whole(parent),
                Access::Shared,
                name,
                span,
            )?;
            current = parent;
        }
        Ok(binding)
    }
    fn sequence(&mut self, expr: &Expr) -> Result<LocalId> {
        if let Kind::Name(name) = &expr.kind {
            let (id, _) = self.lookup(name, &expr.span)?;
            let ty = self.ty(id);
            if matches!(ty, Ty::ByteArray | Ty::Arguments) || ty.literal_element().is_some() {
                return Ok(id);
            }
        }
        let id = self.expr(expr)?;
        let ty = self.ty(id);
        if !matches!(ty, Ty::Bytes | Ty::Text) && ty.literal_element().is_none() {
            return Err(Error::new(
                expr.span.clone(),
                format!(
                    "expected Bytes, found {}",
                    self.ty(id).name(&self.defs.aliases)
                ),
            ));
        }
        Ok(id)
    }
    fn mismatch(&self, site: &Span, expected: Ty, actual: Ty) -> Error {
        if let Some(error) = self
            .defs
            .aliases
            .records
            .declaration_mismatch(expected, actual, site)
        {
            return error;
        }
        let message =
            crate::identity::mismatch(expected, actual, &self.brands).unwrap_or_else(|| {
                format!(
                    "expected {}, found {}",
                    expected.name(&self.defs.aliases),
                    actual.scoped_name(&self.defs.aliases, &self.file_parameters)
                )
            });
        Error::new(site.clone(), message)
    }

    fn expect(&mut self, expr: &Expr, ty: Ty) -> Result<LocalId> {
        let id = self.expr_with_type(expr, Some(ty))?;
        let actual = self.ty(id);
        if ty != actual {
            return Err(self.mismatch(&expr.span, ty, actual));
        }
        Ok(id)
    }
    // Branch directly from each operand. Materializing a combined Bool
    // would join paths before the consumer could use the left guard.
    fn branch(&mut self, expr: &Expr, yes: BlockId, no: BlockId) -> Result<()> {
        match &expr.kind {
            Kind::And(left, right) | Kind::Or(left, right) => {
                let rhs = self.new_block(&right.span);
                if matches!(expr.kind, Kind::Or(..)) {
                    self.branch(left, yes, rhs)?;
                } else {
                    self.branch(left, rhs, no)?;
                }
                self.current = rhs;
                self.branch(right, yes, no)
            }
            Kind::Not(inner) => self.branch(inner, no, yes),
            _ => {
                let test = self.expect(expr, Ty::Bool)?;
                self.exit(Exit::Branch { test, yes, no }, &expr.span);
                Ok(())
            }
        }
    }

    // A branch can create a fresh reference. Copying an existing exclusive
    // reference by name still goes through the ordinary move checks.
    fn branch_value(&mut self, expr: &Expr, expected: Option<Ty>) -> Result<LocalId> {
        if bytes::projection(expr) {
            self.byte_reference(expr, Access::Shared)
        } else if let Kind::Member(base, _) = &expr.kind
            && matches!(base.kind, Kind::Shared(_) | Kind::Borrow(_))
            && let Some(alias) = self.borrow_record(expr)?
        {
            self.select_field(alias, &expr.span)
        } else {
            self.expression(expr, expected)
        }
    }

    fn field_allocator(&self, place: Place) -> FieldAllocator {
        let place = self
            .selections
            .get(place.local)
            .and_then(|places| places.first())
            .copied()
            .unwrap_or(place);
        let root = self.held.root(place.local);
        let record = self.ty(root).record().unwrap();
        let field = &self.defs.aliases.records.get(record).fields[place.field.unwrap()];
        let slot = crate::identity::parameter(field.ty).unwrap();
        match record.brands[slot] {
            Some(id) => FieldAllocator::Named(id),
            None => FieldAllocator::Hidden(root, slot),
        }
    }

    fn check_branch_type(
        &self,
        dest: LocalId,
        value: LocalId,
        site: &Span,
        message: &str,
    ) -> Result<()> {
        let (expected, actual) = (self.ty(dest), self.ty(value));
        if expected != actual {
            let mut error = self.mismatch(site, expected, actual);
            error.message = format!("{message}, {}", error.message);
            return Err(error);
        }
        if let Ty::SelectedStorage(view, access) = expected
            && self.selections.get(dest).is_some()
            && self.field_allocator(Place::whole(dest)) != self.field_allocator(Place::whole(value))
        {
            if access == Access::Exclusive {
                return Err(Error::new(
                    site.clone(),
                    "select mutable fields that share a declared parameter or name the same allocator on both inputs",
                ));
            }
            let read = view.read_method();
            return Err(Error::new(
                site.clone(),
                format!(
                    "cannot select &{} fields from different allocators, call `.{read}()` in each branch to select a view",
                    view.owner_name()
                ),
            ));
        }
        Ok(())
    }

    fn conditional(
        &mut self,
        yes: &Branch,
        no: &[Stmt],
        expected: Option<Ty>,
        span: &Span,
    ) -> Result<LocalId> {
        let then_block = self.new_block(span);
        let else_block = self.new_block(span);
        let join = self.new_block(span);
        let mut dest = None;
        let kind = BlockKind::Value(expected);
        for (test, branch) in [(Some(yes), yes.body()), (None, no)] {
            let (returned, value) = if let Some(test) = test {
                self.then_branch(test, then_block, else_block, kind)?
            } else {
                self.current = else_block;
                self.statements(branch, kind)?
            };
            if returned {
                continue;
            }
            let site = branch.last().map_or(span, |stmt| &stmt.span);
            let value = value.unwrap_or_else(|| self.emit(Ty::Unit, Op::Constant(0), site));
            if let Some(ty) = expected
                && self.ty(value) != ty
            {
                return Err(self.mismatch(site, ty, self.ty(value)));
            }
            let result = *dest.get_or_insert_with(|| self.local(self.ty(value)));
            self.check_branch_type(
                result,
                value,
                site,
                "if branches must produce the same type",
            )?;
            self.bind_result(result, value, site);
            self.exit(Exit::Jump(join), site);
        }
        self.current = join;
        Ok(dest.unwrap_or_else(|| {
            self.exit(Exit::Diverge, span);
            self.local(Ty::Never)
        }))
    }

    fn cursor_step(&self, body: &[Stmt]) -> Result<Option<CursorStep>> {
        let Some(Statement::Eval(expr, _) | Statement::Tail(expr)) = body.first().map(|s| &s.kind)
        else {
            return Ok(None);
        };
        let Kind::Match(input, _) = &expr.kind else {
            return Ok(None);
        };
        let (call, propagate) = match &input.kind {
            Kind::Try(inner, _) => (inner.as_ref(), true),
            _ => (input.as_ref(), false),
        };
        let Kind::Method(base, method, args) = &call.kind else {
            return Ok(None);
        };
        let Kind::Name(name) = &base.kind else {
            return Ok(None);
        };
        let Some(&(receiver, _)) = self.names.get(name) else {
            return Ok(None);
        };
        if method != "next"
            || !args.is_empty()
            || !matches!(
                self.ty(receiver),
                Ty::Record(_) | Ty::SelfRef(_, Some(_)) | Ty::Receiver(_, _, Access::Exclusive)
            )
        {
            return Ok(None);
        }
        let (step, result) =
            if let Some((function, Some(_))) = self.inherent_method(base, method)? {
                let sig = &self.signatures[function];
                if !sig.has_only_mut_self() {
                    return Ok(None);
                }
                (CursorStep::Concrete(function, receiver), sig.result)
            } else if let Some((bound, slot)) = self.trait_slot(receiver, method, &call.span)? {
                let contract = &self.defs.traits[bound];
                let sig = &contract.methods[slot];
                if sig.receiver_access != Access::Exclusive || !sig.params.is_empty() {
                    return Ok(None);
                }
                let step = match self.ty(receiver) {
                    Ty::Receiver(..) => CursorStep::Generic,
                    ty => CursorStep::Concrete(
                        contract.selected(ty.record().unwrap()).methods[slot],
                        receiver,
                    ),
                };
                (step, sig.result)
            } else {
                return Ok(None);
            };
        Ok(matches!(
            (propagate, result),
            (
                false,
                Ty::Optional(OptionItem::U8 | OptionItem::View(View::Bytes))
            ) | (true, Ty::Result(ResultShape::OptionalByte, _))
        )
        .then_some(step))
    }

    fn statements(&mut self, stmts: &[Stmt], kind: BlockKind) -> Result<(bool, Option<LocalId>)> {
        let mut tail = None;
        let scope_start = self.releases.len();
        let mut bindings = Vec::new();
        let mut returned = false;
        let mut last_store = None;
        let enclosing_statement = self.lint_statement;
        for (position, s) in stmts.iter().enumerate() {
            self.lint_statement = s.span.start;
            let previous = last_store.take();
            if returned {
                return Err(Error::new(
                    s.span.clone(),
                    "unreachable after control transfer",
                ));
            }
            match &s.kind {
                Statement::Split(fields, rest, expr) => {
                    self.split_record(fields, rest.as_ref(), expr, &s.span)?;
                    for (name, site) in fields
                        .iter()
                        .chain(rest.iter().filter(|(name, _)| name != "_"))
                    {
                        self.body
                            .binding_sites
                            .insert(self.names[name].0, site.clone());
                        bindings.push(name);
                    }
                }
                Statement::Unpack(names, expr) => {
                    self.unpack_pair(names, expr, &s.span)?;
                    self.pattern_sites(names, s.span.start..expr.span.start);
                    bindings.extend(names.iter().filter(|n| *n != "_"));
                }
                Statement::Defer(timing, expr) => {
                    if *timing == Timing::OnError
                        && !matches!(kind, BlockKind::Function | BlockKind::Attempt(_))
                    {
                        return Err(Error::new(
                            s.span.clone(),
                            "errdefer must be directly inside a function or attempt",
                        ));
                    }
                    let release = self.release(expr, *timing)?;
                    release.check(&self.releases)?;
                    self.emit(Ty::Unit, Op::ReserveRelease(release.owner), &s.span);
                    self.releases.push(release);
                }
                Statement::LetElse(binding) => {
                    let name = binding.name();
                    let value = self.let_else(binding)?;
                    self.names.insert(name.clone(), (value, false));
                    bindings.push(name);
                }
                Statement::Let(name, mutable, Some(ty), init) => {
                    self.binding(name, &s.span)?;
                    if self.names.contains_key(name) || self.callback(name).is_some() {
                        return Err(Error::new(s.span.clone(), "shadowing is unsupported"));
                    }
                    let conditions = self.defs.aliases.conditions(ty, name, |n| {
                        let (id, _) = self.lookup(n, &ty.span)?;
                        Ok((id, self.ty(id)))
                    })?;
                    let id = if let Some((mut bound, site)) = conditions {
                        let base = self.defs.aliases.limit_base(ty)?;
                        if *mutable {
                            return Err(Error::new(
                                ty.span.clone(),
                                if base == Ty::Bytes {
                                    "a refined view must be immutable"
                                } else {
                                    "a refined count must be immutable"
                                },
                            ));
                        }
                        for (_, limit) in bound.clauses.iter_mut().flatten() {
                            limit.for_each_slot(&mut |id| {
                                // A slice contributes its length to the bound.
                                let width = match self.ty(*id) {
                                    t @ (Ty::U32 | Ty::U64) => t,
                                    _ => Ty::Usize,
                                };
                                *id = self.emit(width, Op::SnapshotLimit(*id), &ty.span);
                            });
                        }
                        let value = self.expect(init, base)?;
                        let proof = self.emit(Ty::Unit, Op::CheckLimit(value, bound), &init.span);
                        self.body.limit_sites.insert(proof, site);
                        self.bind_local(value, init, &s.span)
                    } else if let Some(predicate) =
                        self.defs.predicate(ty, self.function.policy.as_ref())?
                    {
                        if *mutable {
                            return Err(Error::new(
                                s.span.clone(),
                                "a refined view must be immutable",
                            ));
                        }
                        let value = self.expect(init, Ty::Bytes)?;
                        self.emit(
                            Ty::Unit,
                            Op::CheckPredicate(
                                value,
                                predicate.index(&self.defs.aliases),
                                PredicateSite::Value,
                            ),
                            &init.span,
                        );
                        value
                    } else {
                        let expected = self.annotation(ty)?;
                        if *mutable {
                            check_mutable_binding(expected, &s.span)?;
                        }
                        let value = self.expect(init, expected)?;
                        if matches!(expected, Ty::Buffer(_))
                            || matches!(init.kind, Kind::Copy(_) | Kind::If(..))
                        {
                            value
                        } else {
                            self.bind_local(value, init, &s.span)
                        }
                    };
                    self.let_site(id, s.span.start..ty.span.start, *mutable);
                    self.names.insert(name.clone(), (id, *mutable));
                    bindings.push(name);
                }
                Statement::Let(name, mutable, None, value) => {
                    self.binding(name, &s.span)?;
                    if self.names.contains_key(name) || self.callback(name).is_some() {
                        return Err(Error::new(s.span.clone(), "shadowing is unsupported"));
                    }
                    let dest = if let Some(size) = arenas::fixed(value)? {
                        self.emit(Ty::Arena, Op::FixedArena(size), &value.span)
                    } else if let Some(id) = self.borrow_record(value)? {
                        id
                    } else if bytes::projection(value) {
                        self.byte_reference(value, Access::Shared)?
                    } else if matches!(value.kind, Kind::Range(..)) {
                        self.argument(value, Ty::ByteArray)?
                    } else if matches!(value.kind, Kind::Copy(_) | Kind::Array(..)) {
                        self.expr(value)?
                    } else {
                        let src = self.expr(value)?;
                        if *mutable {
                            check_mutable_binding(self.ty(src), &s.span)?;
                        }
                        if matches!(
                            self.ty(src),
                            Ty::Buffer(_) | Ty::Record(_) | Ty::OwnedFile(_) | Ty::RustOwner(_)
                        ) || matches!(value.kind, Kind::If(..))
                        {
                            src
                        } else {
                            self.bind_local(src, value, &s.span)
                        }
                    };
                    let writable = *mutable
                        || self.ty(dest) == Ty::ByteArray
                            && self.body.slice_parents.get(dest).is_some();
                    self.let_site(dest, s.span.start..value.span.start, *mutable);
                    self.names.insert(name.clone(), (dest, writable));
                    bindings.push(name);
                }
                Statement::Store(place, update, rhs) => {
                    if matches!(&place.kind, Kind::Member(_, field) if field == "ptr") {
                        return Err(Error::new(
                            place.span.clone(),
                            "use `.ptr.* = value` to write the first byte",
                        ));
                    }
                    if let Kind::Member(base, field) = &place.kind {
                        self.store_field(base, field, rhs, *update, &place.span)?;
                        continue;
                    }
                    if let Kind::Deref(reference) = &place.kind {
                        if let Some((id, field)) =
                            self.field_reference(reference, Access::Exclusive)?
                        {
                            self.write_scalar(id, field, rhs, *update, &place.span)?;
                            continue;
                        }
                        if let Some((id, ty)) = self.selected_field(reference, Access::Exclusive)? {
                            self.store_selected(id, ty, rhs, *update, &place.span)?;
                            continue;
                        }
                        if update.is_some() {
                            return Err(Error::new(
                                place.span.clone(),
                                "compound assignment requires a counter",
                            ));
                        }
                        let id = self.byte_reference(reference, Access::Exclusive)?;
                        if self.ty(id) != Ty::ByteRef(Access::Exclusive) {
                            return Err(Error::new(
                                place.span.clone(),
                                "writing through `.*` requires an exclusive byte reference (`&mut u8`)",
                            ));
                        }
                        let byte = self.expect(rhs, Ty::U8)?;
                        self.emit(Ty::Unit, Op::StoreRef(id, byte), &place.span);
                        continue;
                    }
                    if let Kind::Name(name) = &place.kind {
                        let (id, mutable) = self.lookup(name, &place.span)?;
                        if let Ty::ByteRef(access) = self.ty(id) {
                            let message = if access == Access::Exclusive {
                                format!("use `{name}.* = value` to write the borrowed byte")
                            } else {
                                "cannot write through a shared byte reference".into()
                            };
                            return Err(Error::new(place.span.clone(), message));
                        }
                        if let Some(op) = update {
                            if !mutable {
                                return Err(Error::new(
                                    place.span.clone(),
                                    "cannot update an immutable binding",
                                ));
                            }
                            if !self.ty(id).is_counter() {
                                return Err(Error::new(
                                    place.span.clone(),
                                    "expected a usize, u32 or u64 counter",
                                ));
                            }
                            let step = self.expect(rhs, self.ty(id))?;
                            self.assign(id, Op::Binary(*op, id, step), &s.span);
                            continue;
                        }
                        if !mutable
                            || !matches!(
                                self.ty(id),
                                Ty::Bool
                                    | Ty::Enum(_)
                                    | Ty::U8
                                    | Ty::Usize
                                    | Ty::U32
                                    | Ty::U64
                                    | Ty::I64
                            )
                            || self.function.captures.iter().any(|(n, _)| name == n)
                        {
                            return Err(Error::new(
                                place.span.clone(),
                                "assignment requires a mutable local counter, i64, u8 or Bool",
                            ));
                        }
                        let ty = self.ty(id);
                        let value = self.expect(rhs, ty)?;
                        if let Some(lints) = &mut self.lints
                            && place.span.len() == name.len()
                            && let Some(source) = Operand::read(rhs, &self.names)
                        {
                            lints.push(Fact::Assignment {
                                ty,
                                destination: Operand {
                                    id,
                                    span: place.span.clone(),
                                },
                                source,
                            });
                        }
                        self.assign(id, Op::Copy(value), &s.span);
                        continue;
                    }
                    if update.is_some() {
                        return Err(Error::new(
                            place.span.clone(),
                            "expected a local counter or field",
                        ));
                    }
                    let Kind::Index(array, index) = &place.kind else {
                        return Err(Error::new(
                            place.span.clone(),
                            "expected an indexed byte array or Sequence",
                        ));
                    };
                    let Kind::Name(name) = &array.kind else {
                        return Err(Error::new(
                            array.span.clone(),
                            "expected a local byte array or Sequence",
                        ));
                    };
                    let (id, mutable) = self.access(name, &array.span, Access::Exclusive)?;
                    let start = self.loans.len();
                    let item = match self.ty(id) {
                        Ty::ByteArray if mutable => Ty::U8,
                        Ty::Buffer(Storage {
                            view: View::Records(element),
                            ..
                        }) => {
                            if !mutable {
                                return Err(Error::new(
                                    array.span.clone(),
                                    "expected a mutable Sequence",
                                ));
                            }
                            self.loans.push(Loan {
                                place: Place::whole(id),
                                access: Access::Exclusive,
                                span: array.span.clone(),
                            });
                            Ty::Record(element.record())
                        }
                        _ => {
                            return Err(Error::new(
                                array.span.clone(),
                                "expected a mutable byte array or Sequence",
                            ));
                        }
                    };
                    let offset = self.expect(index, Ty::Usize)?;
                    let value = self.expect(rhs, item)?;
                    self.loans.truncate(start);
                    if let Some(lints) = &mut self.lints
                        && let Kind::Constant(index, Ty::Usize) = index.kind
                        && let Kind::Constant(_, Ty::U8) = rhs.kind
                        && self.body.slice_parents.get(id).is_none()
                        && !self
                            .function
                            .params
                            .iter()
                            .chain(&self.function.captures)
                            .any(|(n, _)| n == name)
                    {
                        let current = ByteStore {
                            array: id,
                            index,
                            span: place.span.clone(),
                        };
                        if let Some(previous) = previous {
                            lints.push(Fact::Stores(previous, current.clone()));
                        }
                        last_store = Some(current);
                    }
                    self.emit(Ty::Unit, Op::Store(id, offset, value), &place.span);
                }
                Statement::Break => {
                    let Some((target, scope)) = self.loop_exit else {
                        return Err(Error::new(s.span.clone(), "break outside a loop"));
                    };
                    self.cleanup(scope, false, &s.span);
                    self.exit(Exit::Jump(target), &s.span);
                    returned = true;
                }
                Statement::Loop(body) | Statement::For(body) => {
                    let cursor = self.cursor_step(body)?;
                    if matches!(s.kind, Statement::For(_)) && cursor.is_none() {
                        return Err(Error::new(
                            body[0].span.clone(),
                            "expected a named cursor with next(&mut self) -> Option<u8> or Option<Bytes>, or next()? for Result<Option<u8>, E>",
                        ));
                    }
                    let after = self.new_block(&s.span);
                    let outer = self.loop_exit.replace((after, self.releases.len()));
                    let head = self.new_block(&s.span);
                    self.exit(Exit::Jump(head), &s.span);
                    self.current = head;
                    let repeats = !self.statements(body, BlockKind::Statement)?.0;
                    if repeats {
                        if let Some(cursor) = cursor {
                            let CursorStep::Concrete(function, receiver) = cursor else {
                                return Err(Error::new(
                                    body[0].span.clone(),
                                    "a trait bound cannot prove cursor progress",
                                ));
                            };
                            let proof = crate::termination::cursor_loop(
                                &self.body,
                                head,
                                self.current,
                                receiver,
                                &self.held,
                                &self.defs.aliases,
                                &body[0].span,
                            )?;
                            if proof.counters.is_empty()
                                && let Err(missing) =
                                    self.require(&[Effect::Stall], &proof.header, "stream cursor")
                            {
                                return Err(proof.conflict.unwrap_or(missing));
                            }
                            self.cursor_loops.push((function, proof));
                        } else if self.function.result == Ty::Never {
                            crate::adr_0046_never::event_loop(
                                &self.body,
                                head,
                                &self.defs.services,
                                &s.span,
                            )?;
                        } else {
                            self.stream_loops.push((head, s.span.clone()));
                            self.require(&[Effect::Stall], &s.span, "stream loop")?;
                        }
                        let site = if cursor.is_some() {
                            &body[0].span
                        } else {
                            &s.span
                        };
                        self.exit(Exit::Jump(head), site);
                    }
                    self.loop_exit = outer;
                    // Only a break in this loop can reach its continuation.
                    returned = !self
                        .body
                        .blocks
                        .values()
                        .any(|b| matches!(b.exit, Exit::Jump(id) if id == after));
                    if repeats && cursor.is_none() && self.function.result == Ty::Never {
                        self.body.event_loops.insert(
                            head,
                            crate::adr_0046_never::EventLoop {
                                after,
                                site: s.span.clone(),
                                owner: None,
                            },
                        );
                    }
                    self.current = after;
                }
                Statement::If(yes, Some(no))
                    if position + 1 == stmts.len()
                        && matches!(kind, BlockKind::Value(_) | BlockKind::Attempt(_)) =>
                {
                    let expected = match kind {
                        BlockKind::Value(expected) => expected,
                        BlockKind::Attempt(ty) => Some(ty),
                        _ => unreachable!(),
                    };
                    let value = self.conditional(yes, no, expected, &s.span)?;
                    returned = self.ty(value) == Ty::Never;
                    tail = (!returned).then_some(value);
                }
                Statement::If(_, None)
                    if position + 1 == stmts.len() && matches!(kind, BlockKind::ReturnArm) =>
                {
                    return Err(Error::new(
                        s.span.end..s.span.end,
                        "expected `else` after the value branch",
                    ));
                }
                Statement::While(cond, body) => {
                    let head = self.new_block(&cond.span);
                    self.exit(Exit::Jump(head), &cond.span);
                    self.current = head;
                    let yes = self.new_block(&cond.span);
                    let no = self.new_block(&cond.span);
                    self.branch(cond, yes, no)?;
                    self.current = yes;
                    let outer = self.loop_exit.replace((no, self.releases.len()));
                    let returns = self.statements(body, BlockKind::Statement)?.0;
                    self.loop_exit = outer;
                    if !returns {
                        crate::termination::progress(
                            body,
                            &self.names,
                            &mut self.body,
                            head,
                            self.current,
                            cond,
                        )?;
                        self.exit(Exit::Jump(head), &s.span);
                    }
                    self.current = no;
                }
                Statement::If(branch, other) => {
                    let site = match branch {
                        Branch::Bool(test, _) => &test.span,
                        Branch::Let { arm, .. } => &arm.span,
                    };
                    let yes = self.new_block(site);
                    let no = self.new_block(site);
                    let branch_kind = if position + 1 == stmts.len()
                        && matches!(kind, BlockKind::Function | BlockKind::ReturnArm)
                        && self.function.result != Ty::Unit
                        && other.is_some()
                    {
                        BlockKind::ReturnArm
                    } else {
                        BlockKind::Statement
                    };
                    let yes_returns = self.then_branch(branch, yes, no, branch_kind)?.0;
                    let join = if other.is_some() {
                        self.new_block(&s.span)
                    } else {
                        no
                    };
                    if !yes_returns {
                        self.exit(Exit::Jump(join), &s.span);
                    }
                    self.current = no;
                    if let Some(other) = other {
                        let no_returns = self.statements(other, branch_kind)?.0;
                        if !no_returns {
                            self.exit(Exit::Jump(join), &s.span);
                        }
                        returned = yes_returns && no_returns;
                        self.current = join;
                    }
                }
                Statement::Eval(expr, discarded) => {
                    let id = self.expression(expr, None)?;
                    if self.ty(id) == Ty::Never {
                        if *discarded {
                            return Err(Error::new(
                                s.span.clone(),
                                "a Never call produces no value to discard",
                            ));
                        }
                        returned = true;
                    } else {
                        let ty = self.ty(id);
                        discard::check_statement(
                            &self.defs.aliases,
                            ty,
                            *discarded,
                            s.span.clone(),
                        )?;
                        if *discarded && let Some(lints) = &mut self.lints {
                            let (operand, propagated) = match &expr.kind {
                                Kind::Try(inner, _) => (inner.as_ref(), true),
                                _ => (expr, false),
                            };
                            let line = self
                                .lint_line
                                .take()
                                .filter(|(site, _)| site == &operand.span)
                                .map(|(_, channel)| channel);
                            lints.push(Fact::Discard {
                                function: self.function.span.start,
                                statement: s.span.clone(),
                                ty,
                                line,
                                propagated,
                                call: matches!(expr.kind, Kind::Call(..))
                                    .then(|| expr.span.clone()),
                            });
                        }
                    }
                }
                Statement::Tail(expr) if let BlockKind::Attempt(ty) = kind => {
                    let value = self.expression(expr, Some(ty))?;
                    returned = self.ty(value) == Ty::Never;
                    tail = (!returned).then_some(value);
                }
                Statement::Tail(expr) if let BlockKind::Value(expected) = kind => {
                    let value = self.branch_value(expr, expected)?;
                    returned = self.ty(value) == Ty::Never;
                    tail = (!returned).then_some(value);
                }
                Statement::Tail(expr) if matches!(kind, BlockKind::Statement) => {
                    let id = self.expression(expr, None)?;
                    if self.ty(id) == Ty::Never {
                        returned = true;
                    } else {
                        discard::check_statement(
                            &self.defs.aliases,
                            self.ty(id),
                            false,
                            expr.span.clone(),
                        )?;
                    }
                }
                Statement::Return(expr) | Statement::Tail(expr) => {
                    let id = if self.function.result == Ty::SlicePair {
                        self.return_slices(expr)?
                    } else {
                        self.expression(expr, Some(self.function.result))?
                    };
                    let actual = self.ty(id);
                    if actual == Ty::Never {
                        returned = true;
                        continue;
                    }
                    if actual != self.function.result {
                        return Err(self
                            .mismatch(&expr.span, self.function.result, actual)
                            .related(self.function.span.clone(), "declared return type"));
                    }
                    if let Some(predicate) = self.function.result_predicate {
                        self.emit(
                            Ty::Unit,
                            Op::CheckPredicate(
                                id,
                                predicate.index(&self.defs.aliases),
                                PredicateSite::Return,
                            ),
                            &expr.span,
                        );
                    }
                    if let Some((bound, site)) = &self.function.result_bound {
                        let params: Vec<_> = self
                            .function
                            .params
                            .iter()
                            .map(|(name, _)| self.names[name].0)
                            .collect();
                        let bound = bound.bind(&params);
                        let op = if actual == Ty::READ
                            && matches!(bound.single(), Some((_, crate::adr_0042_reusable_indices::Limit::Slot(i))) if self.ty(*i) == Ty::ByteArray)
                        {
                            Op::CheckRead(id, bound)
                        } else {
                            Op::CheckLimit(id, bound)
                        };
                        let proof = self.emit(Ty::Unit, op, &expr.span);
                        self.body.limit_sites.insert(proof, site.clone());
                    }
                    self.cleanup_result(0, id, &s.span);
                    self.normal_return(id, &s.span)?;
                    returned = true;
                }
            }
        }
        if !returned {
            if matches!(kind, BlockKind::Attempt(_))
                && let Some(result) = tail
            {
                self.cleanup_result(scope_start, result, &stmts.last().unwrap().span);
            } else if let Some(last) = stmts.last() {
                self.cleanup(scope_start, false, &last.span);
            }
        }
        self.releases.truncate(scope_start);
        for name in bindings {
            let (owner, _) = self.names.remove(name).unwrap();
            if let Some(view) = tail {
                self.check_selected_scope(view, owner, &stmts.last().unwrap().span)?;
            }
            if let Some(view) = tail
                && (self.ty(view).borrowed_view() || matches!(self.ty(view), Ty::ByteRef(_)))
                && self.ty(owner) == Ty::ByteArray
                && self.body.slice_parents.get(owner).is_none()
            {
                self.emit(
                    Ty::Unit,
                    Op::CheckEscape(view, owner),
                    &stmts.last().unwrap().span,
                );
            }
        }
        self.lint_statement = enclosing_statement;
        Ok((returned, tail))
    }

    fn expr(&mut self, expr: &Expr) -> Result<LocalId> {
        self.expr_with_type(expr, None)
    }

    fn expr_with_type(&mut self, expr: &Expr, expected: Option<Ty>) -> Result<LocalId> {
        let id = self.expression(expr, expected)?;
        crate::adr_0046_never::value(self.ty(id), &expr.span)?;
        Ok(id)
    }

    fn expression(&mut self, expr: &Expr, expected: Option<Ty>) -> Result<LocalId> {
        let value = self.lower_expression(expr, expected)?;
        let Some(ty @ Ty::Union(set)) = expected else {
            return Ok(value);
        };
        let actual = self.ty(value);
        if ty == actual || actual == Ty::Never {
            return Ok(value);
        }
        if let Ty::Union(subset) = actual
            && set.includes(subset)
        {
            return Ok(self.emit(ty, Op::Copy(value), &expr.span));
        }
        if let Some(ResultShape::Scalar(member)) = ResultShape::from_value(actual)
            && set.contains(member)
        {
            return Ok(self.emit(ty, Op::Inject(value, member), &expr.span));
        }
        Err(self.mismatch(&expr.span, ty, actual))
    }

    fn lower_expression(&mut self, expr: &Expr, expected: Option<Ty>) -> Result<LocalId> {
        let span = &expr.span;
        let (ty, op) = match &expr.kind {
            Kind::Array(byte, size) => {
                if *size > 1024 * 1024 {
                    return Err(Error::new(
                        span.clone(),
                        "interpreter supports local arrays up to 1 MiB",
                    ));
                }
                (
                    Ty::ByteArray,
                    Op::Array(crate::moves::ArrayInit::Fill(*byte), *size),
                )
            }
            Kind::If(yes, no) => {
                return self.conditional(yes, no, expected, span);
            }
            Kind::GrantScope {
                directory,
                handle,
                grant,
                body,
            } => return self.grant_scope(directory, handle, grant, body, expected, span),
            Kind::AllocatorScope {
                pool,
                handle,
                brand,
                body,
            } => {
                return self.allocator_scope(pool, handle, brand, body, expected, span);
            }
            Kind::Block {
                attempt,
                result,
                body,
            } => {
                let ty = self.annotation(result)?;
                crate::adr_0046_never::value(ty, &result.span)?;
                let dest = self.local(ty);
                let join = self.new_block(span);
                let enclosing = self.attempt.clone();
                if *attempt {
                    self.attempt = Some(Attempt::new(
                        ty,
                        &result.span,
                        dest,
                        join,
                        self.releases.len(),
                    )?);
                }
                let kind = if *attempt {
                    BlockKind::Attempt(ty)
                } else {
                    BlockKind::Value(Some(ty))
                };
                let (returned, tail) = self.statements(body, kind)?;
                self.attempt = enclosing;
                if !returned {
                    let site = body.last().map_or(span, |stmt| &stmt.span);
                    let value = tail.ok_or_else(|| {
                        Error::new(
                            site.clone(),
                            format!(
                                "expected a final expression of type {}",
                                ty.name(&self.defs.aliases)
                            ),
                        )
                    })?;
                    crate::adr_0016_typed_blocks::check(
                        &self.defs.aliases,
                        &self.brands,
                        ty,
                        self.ty(value),
                        site,
                        &result.span,
                    )?;
                    self.bind_result(dest, value, site);
                    self.exit(Exit::Jump(join), site);
                }
                self.current = join;
                return Ok(dest);
            }
            Kind::Match(input, arms) => return self.match_expression(input, arms, expected, span),
            Kind::Copy(name) => {
                let (source, _) = self.lookup(name, span)?;
                let ty = self.ty(source);
                let op = match ty {
                    Ty::Union(_) | Ty::Parameter(ParameterType::Copy(_)) => Op::Copy(source),
                    Ty::Record(record) => {
                        let decl = self.defs.aliases.records.get(record);
                        if !decl.copy {
                            return Err(Error::new(
                                span.clone(),
                                format!("{} does not implement Copy", decl.name),
                            )
                            .related(decl.span.clone(), "move-only struct declared here"));
                        }
                        Op::Copy(source)
                    }
                    _ => crate::moves::copy_array(&self.body, source, span)?,
                };
                (ty, op)
            }
            Kind::Move(name) => {
                let (id, _) = self.access(name, span, Access::Exclusive)?;
                if matches!(self.ty(id), Ty::Capability(..)) {
                    return Err(Error::new(
                        span.clone(),
                        "cannot move a borrowed capability, pass it directly",
                    ));
                }
                if matches!(self.ty(id), Ty::AppendFile(_)) {
                    return Err(Error::new(
                        span.clone(),
                        "cannot move a borrowed file, use match move on the owning result",
                    ));
                }
                if matches!(self.ty(id), Ty::BorrowedError(_)) {
                    let message = if self.body.success_enums.contains(&id) {
                        "cannot move a borrowed payload enum"
                    } else {
                        "cannot move a borrowed error"
                    };
                    return Err(Error::new(span.clone(), message));
                }
                if self.ty(id) == Ty::ResultRef {
                    return Err(Error::new(
                        span.clone(),
                        format!("cannot move a borrowed result, inspect it with `match &{name}`"),
                    ));
                }
                if matches!(self.ty(id), Ty::Buffer(_)) {
                    let owner = self.moving_buffer(expr)?;
                    return Ok(self.emit(self.ty(owner), Op::MoveBuffer(owner), span));
                }
                // Generic code transfers T explicitly even when the
                // instantiation has no ownership obligation.
                if matches!(
                    self.ty(id),
                    Ty::Parameter(ParameterType::Value(_) | ParameterType::Copy(_))
                ) || (self.instance.library || self.instance.generic.is_some())
                    && matches!(
                        ResultShape::from_value(self.ty(id)),
                        Some(ResultShape::Scalar(_) | ResultShape::Enum(_))
                    )
                {
                    return Ok(self.emit(self.ty(id), Op::Take(id), span));
                }
                if matches!(
                    self.ty(id),
                    Ty::SelfRef(..) | Ty::Fields(..) | Ty::Receiver(..)
                ) {
                    return Err(Error::new(span.clone(), "cannot move a shared receiver"));
                }
                if !matches!(
                    self.ty(id),
                    Ty::Result(..)
                        | Ty::Error(_)
                        | Ty::OwnedFile(_)
                        | Ty::RustOwner(_)
                        | Ty::ResultPair(_)
                        | Ty::RecoveryPair(..)
                        | Ty::Optional(_)
                        | Ty::Record(_)
                        | Ty::Union(_)
                ) {
                    return Err(Error::new(
                        span.clone(),
                        "expected a Result or a buffer consumed by Buffer.free, or an Option",
                    ));
                }
                self.check_reserved(id, span)?;
                (self.ty(id), Op::Take(id))
            }
            Kind::Slice(..) => {
                let start = self.loans.len();
                let result = self.argument(expr, Ty::Bytes);
                self.loans.truncate(start);
                return result;
            }
            Kind::Pair(left, right) => {
                let parts = if let Some(Ty::ResultPair(pair)) = expected {
                    let [a, b] = pair.types();
                    [self.expect(left, a)?, self.expect(right, b)?]
                } else {
                    [self.expr(left)?, self.expr(right)?]
                };
                let types = parts.map(|id| self.ty(id));
                if let [Ty::Buffer(a), Ty::Buffer(b)] = types {
                    let record = self.defs.aliases.records.storage_pair([a, b], span)?;
                    (Ty::Record(record), Op::Record(parts.to_vec()))
                } else {
                    let pair = recover::ResultPair::new(types, span)?;
                    (Ty::ResultPair(pair), Op::Pair(parts))
                }
            }
            Kind::Range(..) | Kind::Borrow(_) | Kind::Shared(_) => {
                return Err(Error::new(
                    span.clone(),
                    "a byte borrow must be a direct call argument",
                ));
            }
            Kind::SliceLiteral(items) => {
                let mut parts = Vec::with_capacity(items.len());
                let mut elements = items.iter();
                let slice = if let Some(slice) = expected.filter(|t| t.literal_element().is_some())
                {
                    slice
                } else if let Some(first) = elements.next() {
                    let value = self.expr(first)?;
                    parts.push(value);
                    match self.ty(value) {
                        Ty::Text => Ty::TextParts,
                        Ty::Record(r) if self.defs.aliases.records.get(r).copy => {
                            Ty::RecordSlice(r)
                        }
                        Ty::Record(_) => {
                            return Err(Error::new(
                                first.span.clone(),
                                "slice elements must implement Copy",
                            ));
                        }
                        _ => {
                            return Err(Error::new(
                                first.span.clone(),
                                "expected &str or a Copy struct in a slice literal",
                            ));
                        }
                    }
                } else {
                    Ty::TextParts
                };
                let element = slice.literal_element().unwrap();
                for item in elements {
                    parts.push(self.expect(item, element)?);
                }
                (slice, Op::SliceLiteral(parts))
            }
            Kind::Text(_) | Kind::Bytes(_) | Kind::Constant(..) | Kind::Negative(_) => {
                let (ty, value) = literal(expr, expected)?;
                (
                    ty,
                    match value {
                        Input::Bytes(bytes) => Op::Bytes(bytes),
                        Input::Scalar(n) => Op::Constant(n),
                    },
                )
            }
            Kind::Comptime(name, args) => {
                let function = self
                    .target(name, span)
                    .filter(|_| self.callback(name).is_none())
                    .ok_or_else(|| {
                        Error::new(
                            span.clone(),
                            format!("comptime requires a named function, found `{name}`"),
                        )
                    })?;
                let sig = &self.signatures[function];
                if let Some(&effect) = sig.needs.first() {
                    return Err(Error::new(
                        span.clone(),
                        format!(
                            "comptime cannot call `{name}`: requires {}",
                            self.defs.name(effect)
                        ),
                    )
                    .related(sig.span.clone(), "effect declared here"));
                }
                crate::comptime::check_signature(sig, args.len(), span)?;
                let mut inputs = Vec::new();
                for (arg, &(_, ty)) in args.iter().zip(&sig.params) {
                    let (actual, input) = literal(arg, Some(ty))?;
                    if actual != ty {
                        return Err(self.mismatch(&arg.span, ty, actual));
                    }
                    inputs.push(input);
                }
                (sig.result, Op::Comptime(function, inputs))
            }
            Kind::Name(name) if name == "None" => {
                let Some(ty @ Ty::Optional(_)) = expected else {
                    return Err(Error::new(
                        span.clone(),
                        "None requires an expected Option type",
                    ));
                };
                (ty, Op::NoView)
            }
            Kind::FieldLocal(name) if name == "None" => {
                return Err(Error::new(span.clone(), "write `None: None` explicitly"));
            }
            Kind::Name(name) | Kind::FieldLocal(name) => {
                let (id, mutable) = self.lookup(name, span)?;
                let ty = self.ty(id);
                if let Err(mut error) = crate::moves::check_copy(&self.body, id, name, span) {
                    if matches!(expr.kind, Kind::FieldLocal(_))
                        && (ty.owns_resource() || matches!(ty, Ty::Record(_) | Ty::Union(_)))
                    {
                        error.message = format!("use `{name}: move {name}` to transfer ownership");
                    }
                    return Err(error);
                }
                // A later argument can install a handler that changes this counter.
                if !mutable {
                    return Ok(id);
                }
                (ty, Op::Copy(id))
            }
            Kind::Catch(..) => return self.catch(expr),
            Kind::Handle(inner, handler, args, site) => {
                let Some(h) = self.defs.handlers.iter().find(|h| h.name == *handler) else {
                    return Err(Error::new(
                        site.clone(),
                        format!("unknown handler `{handler}`"),
                    ));
                };
                let mut captures = stateful::bind(
                    &self.defs.aliases,
                    h,
                    args,
                    site,
                    &self.body,
                    |name, span, access| self.access(name, span, access),
                )?;
                let depth = self.loans.len();
                for ((slot, arg), (_, ty)) in captures.iter_mut().zip(args).zip(&h.captures) {
                    let id = *slot;
                    if matches!(ty, Ty::SelfRef(..)) {
                        *slot = self.lend_receiver(
                            id,
                            arg.access == Access::Exclusive,
                            *ty,
                            &arg.span,
                        )?;
                        continue;
                    }
                    if matches!(
                        self.ty(id),
                        Ty::Buffer(_) | Ty::ByteArray | Ty::OwnedFile(_) | Ty::RustOwner(_)
                    ) {
                        self.emit(Ty::Unit, Op::CheckLive(self.body.storage(id)), site);
                    } else if self.ty(id) == Ty::Usize {
                        // A local attempt can resume after ? exits the handle
                        // before its normal continuation. Invalidate at entry.
                        self.assign(id, Op::ForgetCounter, site);
                    }
                }
                // A request can change a field before an early exit.
                self.forget_written_fields(depth, site);
                // Methods use the enclosing providers, before this installation.
                let methods = h
                    .methods
                    .iter()
                    .map(|&function| {
                        let method = &self.signatures[function];
                        let types = captures
                            .iter()
                            .zip(args)
                            .map(|(&id, arg)| (self.ty(id), &arg.span))
                            .collect::<Vec<_>>();
                        let (_, mut effects) = crate::identity::instantiate(
                            &self.defs.aliases,
                            method,
                            &self.brands,
                            &types,
                        )?;
                        crate::adr_0030_generic_scopes::instantiate(
                            &self.defs.aliases,
                            &self.file_parameters,
                            method,
                            &types,
                            &mut effects,
                            method.result,
                        )?;
                        // Check control effects where the request is made.
                        // Ordinary services come from the installer.
                        effects.retain(|e| e.raised().is_none());
                        let providers = self.require(&effects, site, &method.name)?;
                        Ok(Call {
                            function,
                            providers,
                        })
                    })
                    .collect::<Result<_>>()?;
                let slot = self.body.installations.len();
                let Effect::User(service) = h.effect else {
                    unreachable!("only source effects have handlers")
                };
                self.body.installations.push(Installation {
                    service,
                    captures,
                    methods,
                    span: site.clone(),
                });
                self.active.push((h.effect, slot));
                let result = self.expression(inner, expected);
                self.active.pop();
                self.loans.truncate(depth);
                return result;
            }
            Kind::Method(receiver, name, args)
                if name == "raise" && matches!(&receiver.kind, Kind::Name(n) if n == "Raise") =>
            {
                return self.raise(args, span);
            }
            Kind::Method(receiver, name, args) if matches!(&receiver.kind, Kind::Name(n) if matches!(n.as_str(),"Buffer"|"String"|"Sequence")) =>
            {
                let Kind::Name(owner) = &receiver.kind else {
                    unreachable!()
                };
                if owner == "String" && name == "concat" {
                    self.concat(args, span)?
                } else if name == "swap" && owner != "Sequence" {
                    self.swap_storage(owner, args, span)?
                } else if name == "free" {
                    let release = self.release(expr, Timing::Always)?;
                    self.check_reserved(release.owner, span)?;
                    (Ty::Unit, release.operation(release.owner))
                } else if name == "empty"
                    && args.is_empty()
                    && let Some(Ty::Buffer(storage)) = expected
                    && owner == storage.name()
                {
                    (Ty::Buffer(storage), Op::EmptyBuffer)
                } else if name == "empty"
                    && args.is_empty()
                    && owner == "String"
                    && let Some(brand) = self.only_brand()
                {
                    (
                        Ty::Buffer(Storage {
                            brand,
                            view: View::Text,
                        }),
                        Op::EmptyBuffer,
                    )
                } else if owner == "Sequence" {
                    let message = if name == "empty" {
                        "use `let mut items: Sequence<Item, A> = Sequence.empty();`".to_owned()
                    } else {
                        format!("invalid Sequence method `{name}`")
                    };
                    return Err(Error::new(span.clone(), message));
                } else {
                    return Err(Error::new(
                        span.clone(),
                        format!("use `let mut owner: {owner}<A> = {owner}.empty();`"),
                    ));
                }
            }
            Kind::Applied(_) => {
                return Err(Error::new(
                    span.clone(),
                    "expected an operation on this effect",
                ));
            }
            Kind::Method(receiver, name, args)
                if let Kind::Name(local) = &receiver.kind
                    && let Some(&(id, _)) = self.names.get(local)
                    && let Ty::AppendDir(policy) = self.ty(id) =>
            {
                self.open_file(receiver, name, args, policy, span)?
            }
            Kind::Method(receiver, name, args)
                if let Kind::Name(n) = &receiver.kind
                    && matches!(n.as_str(), "AppendFile" | "ReadFile")
                    && name == "close" =>
            {
                self.close_file(n, args, span)?
            }
            Kind::Method(receiver, name, args)
                if let Kind::Name(local) = &receiver.kind
                    && let Some(&(id, _)) = self.names.get(local)
                    && let Ty::AppendFile(policy) | Ty::OwnedFile(policy) = self.ty(id) =>
            {
                self.file_transfer(receiver, name, args, policy, span)?
            }
            Kind::Method(receiver, name, args)
                if name == "reset"
                    && let Kind::Name(pool) = &receiver.kind
                    && self
                        .names
                        .get(pool)
                        .is_some_and(|&(id, _)| self.ty(id) == Ty::Arena) =>
            {
                if !args.is_empty() {
                    return Err(Error::new(span.clone(), "Arena.reset takes no arguments"));
                }
                let id = self.arena(pool, &receiver.span)?;
                self.require(&[Effect::Reset], span, "Arena.reset")?;
                (Ty::Unit, Op::Reset(id))
            }
            Kind::Method(receiver, name, args) => {
                if let Some(release) =
                    self.rust_release(receiver, name, args, Timing::Always, span)?
                {
                    (Ty::Unit, release.operation(release.owner))
                } else if let Some(effect) = self.request_effect(receiver)? {
                    self.request(effect, name, args, span)?
                } else if let Some((function, receiver)) = self.inherent_method(receiver, name)? {
                    self.function_call(function, receiver, args, span, Route::Bare)?
                } else if let Some((_, ty, op)) =
                    self.trait_method(receiver, name, args, span, Route::Bare)?
                {
                    (ty, op)
                } else if args.is_empty()
                    && matches!(name.as_str(), "bytes" | "asStr" | "len" | "clear")
                    && let Some(view) = self.storage_method(receiver, name, span)?
                {
                    view
                } else if name == "mapErr" {
                    self.map_error(receiver, args, span)?
                } else if matches!(name.as_str(), "appendGrowing" | "appendWithinCapacity") {
                    self.append(Some(receiver), name, args, span)?
                } else if matches!(name.as_str(), "offset" | "incomplete") && args.is_empty() {
                    let info = self.inspect_error(receiver, Errors::UTF8)?;
                    if name == "offset" {
                        (Ty::Usize, Op::Utf8Offset(info))
                    } else {
                        (Ty::Bool, Op::Utf8Incomplete(info))
                    }
                } else if name == "code" && args.is_empty() {
                    let info = self.inspect_error(receiver, Errors::PANIC)?;
                    (Ty::Usize, Op::PanicCode(info))
                } else if let Kind::Name(local) = &receiver.kind
                    && args.is_empty()
                    && let (id, mutable) = self.lookup(local, &receiver.span)?
                    && let Ty::Buffer(storage) = self.ty(id)
                {
                    match name.as_str() {
                        "clear" if !matches!(storage.view, View::Records(_)) => {
                            if !mutable {
                                return Err(Error::new(
                                    span.clone(),
                                    "clear requires a mutable buffer",
                                ));
                            }
                            self.access(local, span, Access::Exclusive)?;
                            (Ty::Unit, Op::Clear(Place::whole(id)))
                        }
                        "len" => {
                            let bytes = self.emit(storage.view.ty(), Op::BufferView(id), span);
                            (Ty::Usize, Op::Len(bytes))
                        }
                        method if method == storage.view.read_method() => {
                            (storage.view.ty(), Op::BufferView(id))
                        }
                        _ => {
                            return Err(Error::new(
                                span.clone(),
                                format!("invalid {} method `{name}`", storage.name()),
                            ));
                        }
                    }
                } else if name == "len" && args.is_empty() {
                    (Ty::Usize, Op::Len(self.sequence(receiver)?))
                } else {
                    return Err(Error::new(span.clone(), format!("unknown method `{name}`")));
                }
            }
            Kind::Deref(reference) => {
                if let Some((id, field)) = self.field_reference(reference, Access::Shared)? {
                    return self.read_held_field(id, field, span);
                }
                if let Some((id, ty)) = self.selected_field(reference, Access::Shared)? {
                    return Ok(self.emit(ty, Op::LoadRef(id), span));
                }
                let id = self.byte_reference(reference, Access::Shared)?;
                (Ty::U8, Op::LoadRef(id))
            }
            Kind::Member(base, variant)
                if let Kind::Name(name) = &base.kind
                    && !self.names.contains_key(name)
                    && let Some(id) = self.defs.aliases.value_enum(name) =>
            {
                let (_, tag) = self.defs.aliases.variant(name, variant, span)?;
                (Ty::Enum(id), Op::Constant(tag))
            }
            Kind::Member(_, field) if field == "ptr" => {
                return Err(Error::new(
                    span.clone(),
                    "bind or pass the reference, or use `.ptr.*` to read its byte",
                ));
            }
            Kind::Construct(name, fields) => self.construct(name, fields, span, expected)?,
            Kind::Member(base, field) => return self.project(base, field, span),
            Kind::Index(bytes, index) => {
                let seq = self.sequence(bytes)?;
                if self.ty(seq) == Ty::Text {
                    return Err(Error::new(
                        span.clone(),
                        "cannot index &str, use bytes(text)[i] for a byte",
                    ));
                }
                let item = match self.ty(seq) {
                    Ty::Arguments => Ty::Bytes,
                    ty => ty.literal_element().unwrap_or(Ty::U8),
                };
                (item, Op::Index(seq, self.expect(index, Ty::Usize)?))
            }
            Kind::Not(value) => (Ty::Bool, Op::Not(self.expect(value, Ty::Bool)?)),
            Kind::Binary(op, a, b) => {
                let width = expected.filter(|ty| {
                    ty.is_counter()
                        && matches!(
                            op,
                            Binary::Add | Binary::Sub | Binary::Mul | Binary::Div | Binary::Rem
                        )
                });
                let left = self.expr_with_type(a, width)?;
                let input = self.ty(left);
                let output = match (op, input) {
                    (Binary::Mul | Binary::Div | Binary::Rem, t) if t.unsigned_bits().is_some() => {
                        input
                    }
                    (Binary::Mul | Binary::Div | Binary::Rem, _) => {
                        return Err(Error::new(
                            span.clone(),
                            format!("operator {} requires unsigned operands", op.symbol()),
                        ));
                    }
                    (Binary::Add | Binary::Sub, Ty::Float) => Ty::Float,
                    (_, Ty::Float) => Ty::Bool,
                    (Binary::Add | Binary::Sub, t) if t.is_counter() => input,
                    (
                        Binary::Eq | Binary::Ne,
                        Ty::Bool | Ty::Enum(_) | Ty::U8 | Ty::Int | Ty::I64,
                    ) => Ty::Bool,
                    (
                        Binary::Lt | Binary::Le | Binary::Gt | Binary::Ge,
                        Ty::U8 | Ty::Int | Ty::I64,
                    ) => Ty::Bool,
                    (_, t) if t.is_counter() => Ty::Bool,
                    _ => {
                        return Err(Error::new(
                            span.clone(),
                            format!(
                                "operator does not accept {}",
                                input.name(&self.defs.aliases)
                            ),
                        ));
                    }
                };
                let right = self.expect(b, input)?;
                if let Some(lints) = &mut self.lints
                    && let Some(left) = Operand::read(a, &self.names)
                    && let Some(right) = Operand::read(b, &self.names)
                {
                    lints.push(Fact::Binary {
                        statement: self.lint_statement,
                        op: *op,
                        ty: input,
                        left,
                        right,
                    });
                }
                let operation = if input == Ty::Float {
                    Op::FloatBinary(*op, left, right)
                } else {
                    Op::Binary(*op, left, right)
                };
                (output, operation)
            }
            Kind::And(a, b) | Kind::Or(a, b) => {
                let short = matches!(expr.kind, Kind::Or(..));
                let result = self.emit(Ty::Bool, Op::Constant(usize::from(short)), &a.span);
                let right = self.new_block(&b.span);
                let join = self.new_block(span);
                if short {
                    self.branch(a, join, right)?;
                } else {
                    self.branch(a, right, join)?;
                }
                self.current = right;
                let rhs = self.expect(b, Ty::Bool)?;
                self.assign(result, Op::Copy(rhs), &b.span);
                self.exit(Exit::Jump(join), &b.span);
                self.current = join;
                return Ok(result);
            }
            Kind::Try(inner, question) => {
                let (result, forwarded) = if let Some((ty, op)) = self.marked_call(inner)? {
                    crate::adr_0046_never::value(ty, &inner.span)?;
                    let id = self.emit(ty, op, &inner.span);
                    let Ty::Result(ok, _) = ty else {
                        // This instance returns normally. Check the original
                        // open contract even if no caller currently raises.
                        let releases = self.releases.iter().map(|r| r.owner).collect();
                        self.emit(Ty::Unit, Op::CheckCallbackExit(releases), &inner.span);
                        return Ok(id);
                    };
                    (id, Some(ok.ty()))
                } else {
                    (self.expr(inner)?, None)
                };
                let (boundary, decl) = self
                    .attempt
                    .as_ref()
                    .map_or((self.function.result, &self.function.span), |a| {
                        (self.ty(a.dest), &a.declaration)
                    });
                let ty = if let Some(ty) = forwarded {
                    ty
                } else {
                    recover::success_type(
                        &self.defs.aliases,
                        self.ty(result),
                        boundary,
                        decl,
                        question.clone(),
                    )?
                };
                let dest = self.local(ty);
                if matches!(ty, Ty::Error(_)) {
                    self.body.success_enums.insert(dest);
                }
                let success = self.new_block(span);
                let failure = self.new_block(question);
                self.exit(
                    Exit::Propagate {
                        result,
                        dest,
                        success,
                        failure,
                    },
                    question,
                );
                self.current = failure;
                if forwarded.is_some() {
                    self.escape(result, &inner.span);
                } else if let Some(attempt) = self.attempt.clone() {
                    self.cleanup(attempt.scope, true, question);
                    self.assign(attempt.dest, Op::Copy(result), question);
                    self.exit(Exit::Jump(attempt.join), question);
                } else {
                    self.cleanup(0, true, question);
                    self.normal_return(result, question)?;
                }
                self.current = success;
                return Ok(dest);
            }
            Kind::Call(name, args) if name == "panic" => {
                self.require(&[Effect::Panic], span, name)?;
                let [info] = args.as_slice() else {
                    return Err(Error::new(span.clone(), "panic expects one PanicInfo"));
                };
                let error = if let Kind::Name(_) | Kind::Move(_) | Kind::Copy(_) = info.kind {
                    let value = self.expect(info, Ty::Error(Errors::PANIC))?;
                    self.emit(
                        Ty::Error(Errors::PANIC),
                        Op::SetInfoExit(value, InfoExit::Panic),
                        span,
                    )
                } else {
                    let code = crate::adr_0048_panic_recovery::code(info)?;
                    self.emit(
                        Ty::Error(Errors::PANIC),
                        Op::Failure(crate::stream::Failure::Panic(code)),
                        span,
                    )
                };
                self.escape(error, span);
                return Ok(self.local(Ty::Never));
            }
            Kind::Call(name, args) if name == "Err" => {
                let [arg] = args.as_slice() else {
                    return Err(Error::new(span.clone(), "Err expects one argument"));
                };
                let Some(ty @ Ty::Result(success, errors)) = expected else {
                    return Err(Error::new(
                        span.clone(),
                        "Err requires an expected Result type",
                    ));
                };
                if matches!(success, ResultShape::Recovery(..)) && !errors.owns() {
                    let (actual, op) = self.retry_error(arg, ty)?;
                    if actual != ty {
                        return Err(self.mismatch(&arg.span, ty, actual));
                    }
                    return Ok(self.emit(ty, op, span));
                }
                if let Kind::Name(name) | Kind::Move(name) | Kind::Copy(name) = &arg.kind
                    && let Some(&(id, _)) = self.names.get(name)
                {
                    match self.ty(id) {
                        Ty::Error(_) | Ty::Enum(_) => {
                            let id = self.error_local(arg)?;
                            let Ty::Error(member) = self.ty(id) else {
                                unreachable!()
                            };
                            if !errors.contains(member) {
                                return Err(Error::new(
                                    arg.span.clone(),
                                    format!(
                                        "invalid error for {}, cannot return {}",
                                        errors.name(&self.defs.aliases),
                                        member.except(errors).name(&self.defs.aliases)
                                    ),
                                ));
                            }
                            return Ok(self.emit(ty, Op::Copy(id), span));
                        }
                        Ty::BorrowedError(_) => {
                            return Err(Error::new(
                                arg.span.clone(),
                                "cannot return a borrowed error by value",
                            ));
                        }
                        _ => {}
                    }
                }
                if let Some((member, op)) = self.error_constructor(arg, Some((success, errors)))? {
                    if !errors.contains(member) {
                        return Err(Error::new(
                            arg.span.clone(),
                            format!("invalid error for {}", errors.name(&self.defs.aliases)),
                        ));
                    }
                    return Ok(self.emit(ty, op, span));
                }
                let failure = recover::failure(&self.defs.aliases, arg, errors)?;
                (ty, Op::Failure(failure))
            }
            Kind::PolicyCall(name, _, args) => {
                let function = self.target(name, span).ok_or_else(|| {
                    Error::new(span.clone(), format!("unknown function `{name}`"))
                })?;
                self.function_call(function, None, args, span, Route::Bare)?
            }
            Kind::Call(name, args) => self.call(name, args, span, expected)?,
        };
        if ty == Ty::SlicePair {
            return Err(Error::new(
                span.clone(),
                "bind both slices with `let (left, right) = ...;`",
            ));
        }
        if ty == Ty::Never && self.function.result != Ty::Never && !matches!(op, Op::Abort) {
            self.require(&[Effect::Stall], span, "call returning Never")?;
        }
        if self.lints.is_some()
            && let Some(channel) = crate::lint::line_output(self.defs, &op)
        {
            self.lint_line = Some((span.clone(), channel));
        }
        let id = self.emit(ty, op, span);
        if ty == Ty::Never {
            self.exit(Exit::Diverge, span);
        }
        Ok(id)
    }

    fn require(
        &mut self,
        effects: &[Effect],
        site: &Span,
        operation: &str,
    ) -> Result<Vec<Provider>> {
        for &effect in effects {
            if !self.active.iter().any(|(e, _)| *e == effect)
                && !self.required.iter().any(|(e, _)| *e == effect)
            {
                self.required.push((effect, site.clone()));
            }
        }
        explicit::require(
            self.defs,
            self.function,
            &self.active,
            effects,
            site,
            operation,
        )
    }

    fn call_arguments(
        &mut self,
        name: &str,
        callee: &Signature,
        receiver: Option<&Expr>,
        callback: Option<&Callback>,
        args: &[Expr],
        span: &Span,
    ) -> Result<Vec<LocalId>> {
        let offset = usize::from(receiver.is_some());
        let argument = |index| callee.argument_at(receiver, args, index);
        let count = callee.params.len() + callee.callbacks.len() - offset;
        if args.len() != count {
            let noun = if count == 1 { "argument" } else { "arguments" };
            return Err(Error::new(
                span.clone(),
                format!("{name} expects {count} {noun}, got {}", args.len()),
            ));
        }
        let start = self.loans.len();
        let mut values = Vec::new();
        let mut pending_results = Vec::new();
        for (index, (_, ty)) in callee.params.iter().enumerate() {
            let arg = argument(index);
            // Dot syntax borrows a record according to its method signature.
            // A copied enum takes the ordinary value path below.
            if index == 0 && receiver.is_some() && matches!(ty, Ty::SelfRef(..) | Ty::Fields(..)) {
                values.push(self.method_receiver(arg, *ty)?);
            } else if let Ty::OwnedFile(want) = *ty {
                let value = self.expr(arg)?;
                if !matches!(self.ty(value), Ty::OwnedFile(got) if want.accepts_policy(got)) {
                    return Err(self.mismatch(&arg.span, *ty, self.ty(value)));
                }
                values.push(value);
            } else if let Ty::Result(want, errors) = *ty
                && ty.owns_resource()
            {
                // When only the opposite case owns storage, this payload has
                // no allocator. Evaluate it in order, then use the other inputs
                // to bind the identity before constructing the Result.
                if let Kind::Call(n, fields) = &arg.kind
                    && let [payload] = fields.as_slice()
                {
                    match (n.as_str(), want) {
                        ("Ok", ResultShape::Recovery(_, RecoveryValue::Scalar(scalar))) => {
                            let value = self.expect(payload, scalar.ty())?;
                            values.push(value);
                            pending_results.push((index, n, Op::Ok(value)));
                            continue;
                        }
                        ("Ok", ResultShape::Recovery(_, RecoveryValue::Storage(view))) => {
                            let value = self.expr(payload)?;
                            // Infer the brand in the caller's namespace before
                            // comparing it with any other argument.
                            if let Ty::Buffer(storage) = self.ty(value)
                                && storage.view == view
                            {
                                let result = crate::identity::substitute(*ty, |_| storage.brand);
                                values.push(self.emit(result, Op::Ok(value), &arg.span));
                            } else {
                                return Err(Error::new(
                                    payload.span.clone(),
                                    format!(
                                        "expected {}, found {}",
                                        view.owner_name(),
                                        self.ty(value).name(&self.defs.aliases)
                                    ),
                                ));
                            }
                            continue;
                        }
                        ("Err", _) if ty.holds_buffer() && errors.owns() => {
                            let (brand, op) = self.inline_finish(payload, want, errors)?;
                            if let Some(brand) = brand {
                                let result = crate::identity::substitute(*ty, |_| brand);
                                values.push(self.emit(result, op, &arg.span));
                            } else {
                                // The error has no owner. Materialize its fields
                                // now, then bind the Result from a later argument.
                                let error = self.emit(Ty::Error(errors), op, &arg.span);
                                values.push(error);
                                pending_results.push((index, n, Op::Copy(error)));
                            }
                            continue;
                        }
                        ("Err", ResultShape::Recovery(..)) if !errors.owns() => {
                            let (actual, op) = self.retry_error(payload, *ty)?;
                            values.push(self.emit(actual, op, &arg.span));
                            continue;
                        }
                        ("Err", ResultShape::Buffer(_) | ResultShape::Record(_))
                            if ty.holds_buffer() && !errors.owns() =>
                        {
                            let error = self.error_field(payload, Ty::Error(errors))?;
                            values.push(error);
                            pending_results.push((index, n, Op::Copy(error)));
                            continue;
                        }
                        _ => {}
                    }
                }
                // A move produces a fresh Result slot. Match the shape here,
                // then infer its allocator alongside the other arguments.
                let expected = matches!(&arg.kind, Kind::Call(n, _) if n == "Ok").then_some(*ty);
                let value = self.expr_with_type(arg, expected)?;
                let actual = self.ty(value);
                let matches = match (want, actual) {
                    (ResultShape::File(want), Ty::Result(ResultShape::File(got), e)) => {
                        want.accepts_policy(got) && errors == e
                    }
                    (ResultShape::Buffer(want), Ty::Result(ResultShape::Buffer(got), e)) => {
                        got.view == want.view && errors == e
                    }
                    (
                        ResultShape::Recovery(want, a),
                        Ty::Result(ResultShape::Recovery(got, b), e),
                    ) => a == b && got.accepted_by(want) && errors == e,
                    (ResultShape::Record(want), Ty::Result(ResultShape::Record(got), e)) => {
                        got.accepted_by(want) && errors == e
                    }
                    _ => false,
                };
                if !matches {
                    return Err(Error::new(
                        arg.span.clone(),
                        format!(
                            "{name} expects {}, found {}",
                            ty.name(&self.defs.aliases),
                            actual.scoped_name(&self.defs.aliases, &self.file_parameters)
                        ),
                    ));
                }
                values.push(value);
            } else if let Ty::Record(want) = *ty
                && ty.owns_resource()
            {
                let value = self.expr(arg)?;
                let actual = self.ty(value);
                if !matches!(actual, Ty::Record(got) if got.accepted_by(want)) {
                    return Err(self.mismatch(&arg.span, *ty, actual).related(
                        callee.span.clone(),
                        format!(
                            "parameter `{}` of `{name}` requires the record by value",
                            callee.params[index].0
                        ),
                    ));
                }
                values.push(value);
            } else if callee.owners.contains_key(&index) {
                let owner = if matches!(arg.kind, Kind::Move(_) | Kind::Name(_) | Kind::Borrow(_)) {
                    self.moving_buffer(arg)?
                } else {
                    let value = self.expr(arg)?;
                    if !matches!(self.ty(value), Ty::Buffer(_)) {
                        return Err(Error::new(arg.span.clone(), "expected an owned Buffer"));
                    }
                    value
                };
                self.loans.push(Loan {
                    place: Place::whole(owner),
                    access: Access::Exclusive,
                    span: arg.span.clone(),
                });
                values.push(owner);
            } else {
                values.push(self.argument(arg, *ty)?);
            }
        }
        for (i, constructor, op) in pending_results {
            let formal = callee.params[i].1;
            let slot = crate::identity::parameter(formal).unwrap();
            let brand = if let Some(callback) = callback {
                crate::identity::parameter(self.function.params[callback.brand_inputs[slot]].1)
            } else {
                callee
                    .params
                    .iter()
                    .zip(&values)
                    .find_map(|((_, ty), &value)| {
                        crate::identity::parameters(*ty)
                            .zip(crate::identity::parameters(self.ty(value)))
                            .find_map(|(formal, actual)| (formal == slot).then_some(actual))
                    })
            };
            let Some(brand) = brand else {
                return Err(Error::new(
                    argument(i).span.clone(),
                    format!(
                        "cannot infer allocator identity `{}` from {constructor}, bind the Result with an explicit type before calling {name}",
                        callee.brands[slot]
                    ),
                ));
            };
            let ty = crate::identity::substitute(formal, |_| brand);
            values[i] = self.emit(ty, op, &argument(i).span);
        }
        if callee.result.owns_file() {
            for (i, &id) in values.iter().enumerate() {
                let formal = callee.params[i].1;
                if !matches!(formal, Ty::AppendFile(_))
                    && formal
                        .file_scopes()
                        .zip(self.ty(id).file_scopes())
                        .any(|(want, got)| want.grant.is_none() && got.grant.is_some())
                {
                    let message = format!(
                        "{name} could return a file without its grant, declare the grant on the input and result"
                    );
                    return Err(Error::new(argument(i).span.clone(), message)
                        .related(callee.span.clone(), "unqualified file input"));
                }
            }
        }
        for contract in &callee.limits {
            let proof = self.emit(
                Ty::Unit,
                Op::CheckLimit(values[contract.index], contract.bound.bind(&values)),
                &argument(contract.index).span,
            );
            self.body.limit_sites.insert(proof, contract.site.clone());
        }
        for &(param, predicate) in &callee.predicates {
            let proof = self.emit(
                Ty::Unit,
                Op::CheckPredicate(
                    values[param],
                    predicate.index(&self.defs.aliases),
                    PredicateSite::Value,
                ),
                &argument(param).span,
            );
            if let crate::aliases::policies::Predicate::Policy(_, record) = predicate
                && let Some(i) = callee.path_input()
                && record == callee.policy.as_ref().unwrap().record
            {
                self.body
                    .directory_sites
                    .insert(proof, argument(i).span.clone());
            }
        }
        self.forget_written_fields(start, span);
        Ok(values)
    }

    fn forget_written_fields(&mut self, start: usize, span: &Span) {
        for i in start..self.loans.len() {
            let loan = &self.loans[i];
            if loan.access == Access::Exclusive
                && let Some(field) = loan.place.field
            {
                self.emit(Ty::Unit, Op::ForgetField(loan.place.local, field), span);
            }
        }
    }

    fn argument(&mut self, arg: &Expr, ty: Ty) -> Result<LocalId> {
        let span = &arg.span;
        match (&arg.kind, ty) {
            (_, Ty::Fields(..) | Ty::SelfRef(..)) => self.lend_fields(arg, ty),
            (_, Ty::Receiver(bound, _, access)) => self.trait_argument(bound, access, arg),
            (_, Ty::ByteRef(mode)) => self.element_argument(arg, mode),
            (Kind::Name(name), Ty::Capability(..)) => {
                let (id, _) = self.lookup(name, span)?;
                if self.ty(id) != ty {
                    return Err(self.mismatch(span, ty, self.ty(id)));
                }
                Ok(id)
            }
            (_, Ty::AppendDir(_)) => self.directory_argument(arg, ty),
            (_, Ty::AppendFile(_)) => self.append_argument(arg, ty),
            (_, Ty::Arena) => self.arena_argument(arg),
            (_, Ty::Allocator(_)) => Ok(self.resource(arg, buffers::Resource::Allocator)?.0),
            (_, Ty::Buffer(_)) => Ok(self.resource(arg, buffers::Resource::Buffer)?.0),
            (Kind::Method(receiver, name, args), Ty::ByteArray)
                if name == "bytesMut"
                    && args.is_empty()
                    && matches!(
                        self.function.name.as_str(),
                        crate::host::MUTATE
                            | crate::host::SPLIT
                            | crate::host::PARTITION
                            | crate::host::CUT
                    )
                    && self.defs.aliases.visibility.toolchain(&self.function.span) =>
            {
                let (buffer, _) = self.resource(receiver, buffers::Resource::Buffer)?;
                Ok(self.emit(Ty::ByteArray, Op::BufferView(buffer), span))
            }
            (Kind::Method(receiver, name, args), Ty::Bytes)
                if name == "bytes"
                    && args.is_empty()
                    && let Kind::Name(n) = &receiver.kind
                    && self
                        .names
                        .get(n)
                        .is_some_and(|&(id, _)| matches!(self.ty(id), Ty::Buffer(_)))
                    && self.request_effect(receiver)?.is_none() =>
            {
                self.view(n, span)
            }
            (Kind::Range(base, start, end), Ty::ByteArray) => {
                let Kind::Borrow(name) = &base.kind else {
                    return Err(Error::new(
                        span.clone(),
                        "expected `&mut` before the array range",
                    ));
                };
                // A whole-array exclusive loan would conflict with an
                // adjacent range. The flow pass checks this exact slice
                // through the last argument and the call.
                let (array, mutable) = self.lookup(name, span)?;
                if !mutable || self.ty(array) != Ty::ByteArray {
                    return Err(Error::new(span.clone(), "expected a mutable byte array"));
                }
                let start = self.expect(start, Ty::Usize)?;
                let end = self.expect(end, Ty::Usize)?;
                let view = self.emit(Ty::ByteArray, Op::Slice(array, start, end), span);
                self.body.slice_parents.insert(view, array);
                Ok(view)
            }
            (Kind::Borrow(name) | Kind::Name(name), Ty::ByteArray) => {
                let (id, mutable) = self.access(name, span, Access::Exclusive)?;
                if matches!(arg.kind, Kind::Name(_)) && self.body.slice_parents.get(id).is_none() {
                    return Err(Error::new(span.clone(), "expected `&mut` and a byte array"));
                }
                if !mutable || self.ty(id) != Ty::ByteArray {
                    return Err(Error::new(span.clone(), "expected a mutable byte array"));
                }
                self.loans.push(Loan {
                    place: Place::whole(id),
                    access: Access::Exclusive,
                    span: span.clone(),
                });
                Ok(id)
            }
            (_, Ty::ByteArray) => Err(Error::new(span.clone(), "expected `&mut` and a byte array")),
            (Kind::Slice(name, start, end), Ty::Bytes) => {
                let (array, _) = self.lookup(name, span)?;
                if !matches!(self.ty(array), Ty::ByteArray | Ty::Bytes) {
                    return Err(Error::new(span.clone(), "expected a byte array or Bytes"));
                }
                let start = self.expect(start, Ty::Usize)?;
                let end = self.expect(end, Ty::Usize)?;
                self.loans.push(Loan {
                    place: Place::whole(array),
                    access: Access::Shared,
                    span: span.clone(),
                });
                Ok(self.emit(Ty::Bytes, Op::Slice(array, start, end), span))
            }
            _ => self.expect(arg, ty),
        }
    }

    fn request_effect(&self, receiver: &Expr) -> Result<Option<Effect>> {
        match &receiver.kind {
            Kind::Applied(t) => crate::adr_0006_traits_and_effects::Families::applied(
                self.defs,
                t,
                self.function.policy.as_ref(),
            )
            .map(Some),
            Kind::Name(n) if self.defs.families.contains(n) => self
                .defs
                .families
                .visible(n, &receiver.span, &self.active, &self.function.needs)
                .map(Some),
            Kind::Name(n) => Ok(self.defs.effect(n)),
            _ => Ok(None),
        }
    }

    fn request(
        &mut self,
        effect: Effect,
        member: &str,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let name = format!(
            "{}.{member}",
            crate::resources::describe(self.defs, self.function, effect)
        );
        if matches!(
            (effect, member),
            (Effect::Stdin, "read") | (Effect::Stdout | Effect::Stderr, "line")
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
                (Ty::READ, Op::Read(self.argument(arg, Ty::ByteArray)?))
            } else {
                let channel = if effect == Effect::Stderr {
                    LineOutput::Stderr
                } else {
                    LineOutput::Stdout
                };
                (
                    Ty::WRITE,
                    Op::Write(channel, self.argument(arg, Ty::Bytes)?),
                )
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
        let Some((slot, _)) = self.defs.services[id]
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
        self.service_request(id, slot, args, span, Route::Bare)
    }

    fn service_request(
        &mut self,
        id: usize,
        slot: usize,
        args: &[Expr],
        span: &Span,
        route: Route,
    ) -> Result<(Ty, Op)> {
        let service = &self.defs.services[id];
        let op = &service.operations[slot];
        let name = format!("{}.{}", service.name, op.name);
        let provider = self.require(&[Effect::User(id)], span, &name)?[0];
        let suspends = op.needs.contains(&Effect::Suspend);
        if let Some(sites) = &mut self.suspension_sites {
            let handler = match provider {
                Provider::Parameter(_) => None,
                Provider::Local(i) => Some(&self.body.installations[i].methods[slot]),
            };
            if suspends
                || handler.is_some_and(|call| self.body.bound_suspends(self.signatures, call))
            {
                sites.push(span.clone());
            }
        }
        if suspends {
            // Provider operations have no body edge in the call graph.
            if !self.function.needs.contains(&Effect::Suspend) {
                return Err(Error::new(span.clone(), format!("{name} requires Suspend"))
                    .related(op.span.clone(), "this operation may suspend"));
            }
            self.require(&[Effect::Suspend], span, &name)?;
        }
        if op.can_raise() {
            crate::adr_0050_explicit_propagation::check(&self.defs.aliases, op, span, &route)?;
            if route == Route::Catch {
                self.check_providers(&[provider], span)?;
            } else {
                self.require(&op.needs, span, &name)?;
            }
        }
        self.operation(id, slot, provider, &name, args, span)
    }

    fn operation(
        &mut self,
        id: usize,
        slot: usize,
        provider: Provider,
        name: &str,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let op = &self.defs.services[id].operations[slot];
        let callback = self.defs.services[id]
            .callback
            .then(|| self.callback(name).unwrap().0);
        let start = self.loans.len();
        let values = self.call_arguments(name, op, None, callback, args, span)?;
        self.loans.truncate(start);
        let mut result = op.result;
        if let Some(callback) = callback
            && !op.file_parameters.is_empty()
        {
            let lookup = |i: usize| {
                let (input, scope) = callback.file_inputs[i];
                crate::adr_0030_generic_scopes::file(self.function.params[input].1, scope)
            };
            result = result.substitute_file(lookup);
            for ((arg, &value), (_, formal)) in args.iter().zip(&values).zip(&op.params) {
                if formal.file_scopes().next().is_some() {
                    let expected = formal.substitute_file(lookup);
                    if expected != self.ty(value) {
                        let display =
                            |ty: Ty| ty.scoped_name(&self.defs.aliases, &self.file_parameters);
                        return Err(Error::new(
                            arg.span.clone(),
                            format!(
                                "file policy mismatch in {name}: expected {}, found {}",
                                display(expected),
                                display(self.ty(value))
                            ),
                        )
                        .related(callback.span.clone(), "callback declared here"));
                    }
                }
            }
        }
        if let Some(callback) = callback
            && !op.brands.is_empty()
        {
            let lookup = |i: usize| {
                let outer = self.function.params[callback.brand_inputs[i]].1;
                crate::identity::parameter(outer).unwrap()
            };
            result = crate::identity::substitute(result, lookup);
            for ((arg, &value), (_, formal)) in args.iter().zip(&values).zip(&op.params) {
                let required = crate::identity::substitute(*formal, lookup);
                let actual = self.ty(value);
                if let (Some(want), Some(got)) = (
                    crate::identity::parameter(required),
                    crate::identity::parameter(actual),
                ) && want != got
                {
                    return Err(Error::new(
                        arg.span.clone(),
                        format!(
                            "allocator identity mismatch in {name}: expected {}, found {}",
                            self.brands[want], self.brands[got]
                        ),
                    )
                    .related(callback.span.clone(), "callback declared here"));
                }
                if required != actual && crate::identity::parameter(required).is_some() {
                    return Err(self.mismatch(&arg.span, required, actual));
                }
            }
        }
        let bound = op
            .result_bound
            .as_ref()
            .map(|(bound, _)| bound.bind(&values));
        Ok((
            if op.can_raise() {
                op.outcome()?
            } else {
                result
            },
            Op::Call(
                Target::Operation {
                    service: id,
                    provider,
                    slot,
                },
                values,
                bound,
            ),
        ))
    }

    fn call(
        &mut self,
        name: &str,
        args: &[Expr],
        span: &Span,
        expected: Option<Ty>,
    ) -> Result<(Ty, Op)> {
        if let Some(index) = name.strip_prefix("zzAluRustDispatch")
            && let Ok(index) = index.parse::<usize>()
            && self.defs.aliases.visibility.toolchain(span)
        {
            return self.rust_visit(index, args, span);
        }
        // The visitor's Alunan signature checks its callback before dispatch.
        if let Some((index, import)) = self.defs.aliases.visibility.rust.function(name)
            && import.visitor().is_none()
        {
            return self.rust_call(index, args, span);
        }
        if name == "Some" {
            let [item] = args else {
                return Err(Error::new(span.clone(), "Some expects one value"));
            };
            let id = self.expr(item)?;
            let payload = OptionItem::from_ty(self.ty(id))
                .ok_or_else(|| Error::new(item.span.clone(), "Some expects u8, &str or Bytes"))?;
            return Ok((Ty::Optional(payload), Op::Copy(id)));
        }
        if name == "sliceText" || name == "findText" {
            let op = match (name, args) {
                ("sliceText", [text, a, b]) => Op::SliceText(
                    self.expect(text, Ty::Text)?,
                    self.expect(a, Ty::Usize)?,
                    self.expect(b, Ty::Usize)?,
                ),
                ("findText", [text, pattern]) => Op::FindText(
                    self.expect(text, Ty::Text)?,
                    self.expect(pattern, Ty::Text)?,
                ),
                ("sliceText", _) => {
                    return Err(Error::new(
                        span.clone(),
                        "expected sliceText(text, start, end)",
                    ));
                }
                _ => return Err(Error::new(span.clone(), "expected findText(text, pattern)")),
            };
            return Ok((Ty::Optional(OptionItem::View(View::Text)), op));
        }
        if name == "utf8" {
            let [source] = args else {
                return Err(Error::new(span.clone(), "utf8 expects one byte view"));
            };
            return Ok((
                Ty::Result(ResultShape::Text, Errors::UTF8),
                Op::Utf8(self.expect(source, Ty::Bytes)?),
            ));
        }
        if name == "bytes" {
            let [text] = args else {
                return Err(Error::new(span.clone(), "bytes expects one &str"));
            };
            return Ok((Ty::Bytes, Op::Copy(self.expect(text, Ty::Text)?)));
        }
        if name == "abort" {
            if !args.is_empty() {
                return Err(Error::new(span.clone(), "abort expects no arguments"));
            }
            self.require(&[Effect::Abort], span, name)?;
            return Ok((Ty::Never, Op::Abort));
        }
        if let Some((callback, provider)) = self.callback(name) {
            if callback.open() {
                return Err(Error::new(
                    span.clone(),
                    format!("add `?` to {name}, the callback can raise"),
                ));
            }
            return self.operation(callback.service, 0, provider, name, args, span);
        }
        if name == "matchesPath" && self.target(name, span).is_none() {
            let [rule, raw] = args else {
                return Err(Error::new(
                    span.clone(),
                    "expected matchesPath(pattern, name)",
                ));
            };
            return Ok((
                Ty::Bool,
                Op::MatchesPath(self.expect(rule, Ty::Bytes)?, self.expect(raw, Ty::Bytes)?),
            ));
        }
        if matches!(name, "appendGrowing" | "appendWithinCapacity") {
            return self.append(None, name, args, span);
        }
        if let Some(conversion) = Conversion::parse(name) {
            let [arg] = args else {
                return Err(Error::new(
                    span.clone(),
                    format!("{name} expects one argument"),
                ));
            };
            let id = self.expr(arg)?;
            let input = self.ty(id);
            let result = conversion.result(input).ok_or_else(|| {
                Error::new(
                    arg.span.clone(),
                    format!("{name} cannot convert {}", input.name(&self.defs.aliases)),
                )
            })?;
            return Ok((result, Op::Convert(conversion, id)));
        }
        if let Some(bits) = Bits::parse(name) {
            let [a, b] = args else {
                return Err(Error::new(
                    span.clone(),
                    format!("{name} expects two arguments"),
                ));
            };
            let left = self.expr_with_type(a, expected.filter(|t| t.unsigned_bits().is_some()))?;
            let ty = self.ty(left);
            if ty.unsigned_bits().is_none() {
                return Err(Error::new(
                    a.span.clone(),
                    format!("{name} expects an unsigned integer"),
                ));
            }
            let right = self.expect(b, if bits.uses_count() { Ty::Usize } else { ty })?;
            return Ok((ty, Op::Bits(bits, left, right)));
        }
        if matches!(name, "checkedAdd" | "wrappingAdd" | "getByte") {
            let [a, b] = args else {
                return Err(Error::new(
                    span.clone(),
                    format!("{name} expects two arguments"),
                ));
            };
            if name == "getByte" {
                let bytes = self.expect(a, Ty::Bytes)?;
                let index = self.expect(b, Ty::Usize)?;
                return Ok((
                    Ty::Result(ResultShape::U8, Errors::BOUNDS),
                    Op::GetByte(bytes, index),
                ));
            }
            let hint = match (name, expected) {
                ("checkedAdd", Some(Ty::Result(shape, _))) => Some(shape.ty()),
                ("wrappingAdd", ty) => ty,
                _ => None,
            };
            let first = self.expr_with_type(a, hint.filter(|t| t.is_counter()))?;
            let width = self.ty(first);
            if !width.is_counter() {
                return Err(Error::new(
                    a.span.clone(),
                    format!("{name} expects usize, u32 or u64 operands"),
                ));
            }
            let second = self.expect(b, width)?;
            return Ok(if name == "checkedAdd" {
                (
                    Ty::Result(ResultShape::from_value(width).unwrap(), Errors::OVERFLOW),
                    Op::CheckedAdd(first, second),
                )
            } else {
                (width, Op::WrappingAdd(first, second))
            });
        }
        if name == "Ok" {
            let [arg] = args else {
                return Err(Error::new(
                    span.clone(),
                    format!("{name} expects one argument"),
                ));
            };
            if let Some(ty @ Ty::Result(ResultShape::Payload(member), _)) = expected {
                let value = if let Kind::Member(base, _) | Kind::Method(base, ..) = &arg.kind
                    && let Kind::Name(name) = &base.kind
                    && !self.names.contains_key(name)
                    && let Some(actual) = self.defs.aliases.errors(name)
                {
                    if actual != member {
                        return Err(self.mismatch(&arg.span, Ty::Error(member), Ty::Error(actual)));
                    }
                    self.error_field(arg, Ty::Error(member))?
                } else {
                    self.expect(arg, Ty::Error(member))?
                };
                return Ok((ty, Op::Ok(value)));
            }
            let expected_value = match expected {
                Some(Ty::Result(success, _)) => Some(success.ty()),
                _ => None,
            };
            let value = self.expr_with_type(arg, expected_value)?;
            if let Some(ty @ Ty::Result(shape @ ResultShape::Recovery(..), _)) = expected {
                if self.ty(value) != shape.ty() {
                    return Err(self.mismatch(&arg.span, shape.ty(), self.ty(value)));
                }
                return Ok((ty, Op::Ok(value)));
            }
            let success = ResultShape::success(self.ty(value)).ok_or_else(|| {
                Error::new(
                    span.clone(),
                    format!(
                        "unsupported Ok payload of type {}",
                        self.ty(value).name(&self.defs.aliases)
                    ),
                )
            })?;
            let default = match success {
                ResultShape::Recovery(..) | ResultShape::UNIT | ResultShape::BOOL => Errors::WRITE,
                ResultShape::OptionalByte
                | ResultShape::Enum(_)
                | ResultShape::Union(_)
                | ResultShape::INT
                | ResultShape::USIZE
                | ResultShape::Scalar(Scalar::U32 | Scalar::U64 | Scalar::I64 | Scalar::Float) => {
                    Errors::READ
                }
                ResultShape::U8 => Errors::BOUNDS,
                ResultShape::Text => Errors::UTF8,
                ResultShape::Payload(_) => unreachable!("a payload enum needs a declared Result"),
                ResultShape::RustOwner(_) => {
                    unreachable!("only a Rust call constructs an opaque owner")
                }
                ResultShape::Buffer(_) => Errors::MEMORY,
                ResultShape::Record(r) if !r.has_files() => Errors::MEMORY,
                ResultShape::Nested(_, errors) => errors,
                ResultShape::File(_) | ResultShape::Record(_) => match expected {
                    Some(Ty::Result(_, errors)) => errors,
                    _ => {
                        return Err(Error::new(
                            span.clone(),
                            "declare a Result error type for this file owner",
                        ));
                    }
                },
            };
            let errors = match expected {
                Some(Ty::Result(_, errors)) => errors,
                _ => default,
            };
            let ty = Ty::Result(success, errors);
            return Ok((ty, Op::Ok(value)));
        }
        if let Some(template) = self.defs.generic_functions.get(name) {
            return self.generic_call(template, args, span, expected);
        }
        if self.instance.generic.is_some() {
            self.defs.aliases.visibility.check(name, span)?;
        }
        let Some(function) = self.target(name, span) else {
            if name == "finish" {
                return self.finish(args, span);
            }
            return Err(Error::new(
                span.clone(),
                format!("unknown function `{name}`"),
            ));
        };
        self.function_call(function, None, args, span, Route::Bare)
    }

    fn call_providers(
        &mut self,
        mut effects: std::borrow::Cow<'_, [Effect]>,
        span: &Span,
        name: &str,
        route: &Route,
    ) -> Result<Vec<Provider>> {
        if *route == Route::Catch {
            effects.to_mut().retain(|e| e.raised().is_none());
        }
        let providers = self.require(&effects, span, name)?;
        if let Some(sites) = &mut self.suspension_sites
            && effects.contains(&Effect::Suspend)
        {
            sites.push(span.clone());
        }
        if *route == Route::Catch {
            self.check_providers(&providers, span)?;
        }
        Ok(providers)
    }

    fn function_call(
        &mut self,
        function: usize,
        receiver: Option<&Expr>,
        args: &[Expr],
        span: &Span,
        route: Route,
    ) -> Result<(Ty, Op)> {
        let callee = &self.signatures[function];
        let name = &callee.name;
        let raising = callee.can_raise();
        if route != Route::Catch
            && let Some(variable) = self.forwarded_effect(callee, args)
        {
            if matches!(callee.result, Ty::Result(..)) {
                return Err(Error::new(span.clone(),format!(
                    "{name} returns a Result and the forwarded callback can raise, require `{variable}: NoRaise`"))
                    .related(callee.span.clone(), "this helper forwards the callback's effects"));
            }
            if route == Route::Bare {
                return Err(Error::new(
                    span.clone(),
                    format!("add `?` to {name}, the forwarded callback can raise"),
                ));
            }
        }
        if raising {
            crate::adr_0050_explicit_propagation::check(&self.defs.aliases, callee, span, &route)?;
        }
        // Keep explicit argument loans through bind. The callee can write
        // through a receiver before invoking any of its callbacks.
        let start = self.loans.len();
        let values = self
            .call_arguments(name, callee, receiver, None, args, span)
            .map_err(|e| {
                if receiver.is_some() {
                    e.related(callee.span.clone(), "method declared here")
                } else {
                    e
                }
            })?;
        let (result, mut effects) = if callee.brands.is_empty() && callee.file_parameters.is_empty()
        {
            (
                callee.result,
                std::borrow::Cow::Borrowed(callee.needs.as_slice()),
            )
        } else {
            let types = values
                .iter()
                .enumerate()
                .map(|(i, &id)| (self.ty(id), &callee.argument_at(receiver, args, i).span))
                .collect::<Vec<_>>();
            let (result, mut effects) =
                crate::identity::instantiate(&self.defs.aliases, callee, &self.brands, &types)?;
            let result = crate::adr_0030_generic_scopes::instantiate(
                &self.defs.aliases,
                &self.file_parameters,
                callee,
                &types,
                &mut effects,
                result,
            )?;
            (result, std::borrow::Cow::Owned(effects))
        };
        if !callee.receiver_effects.bindings.is_empty() {
            self.trait_effects(callee, &values, effects.to_mut(), span)?;
        }
        let mut providers = self
            .call_providers(effects, span, name, &route)
            .map_err(|e| {
                e.related(
                    callee.span.clone(),
                    format!("{name} declares its effects here"),
                )
            })?;
        for callback in &callee.callbacks {
            providers.push(self.callback_argument(
                callee,
                callback,
                &args[callback.position],
                &values,
                route == Route::Catch,
            )?);
        }
        if let Some(sites) = &mut self.suspension_sites
            && self.body.providers_suspend(self.signatures, &providers)
        {
            sites.push(span.clone());
        }
        self.loans.truncate(start);
        let bound = callee
            .result_bound
            .as_ref()
            .map(|(bound, _)| bound.bind(&values));
        let result = if raising { callee.outcome()? } else { result };
        Ok((
            result,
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

fn literal(expr: &Expr, expected: Option<Ty>) -> Result<(Ty, Input)> {
    let span = &expr.span;
    Ok(match &expr.kind {
        Kind::Text(text) => (Ty::Text, Input::Bytes(text.as_bytes().into())),
        Kind::Bytes(bytes) => (Ty::Bytes, Input::Bytes(bytes.as_slice().into())),
        Kind::Negative(n) => {
            let (ty, max, name) = if expected == Some(Ty::I64) {
                (Ty::I64, usize::MAX, "i64")
            } else {
                (
                    Ty::Int,
                    crate::adr_0069_compilation_targets::maximum(),
                    "Int",
                )
            };
            if *n > max / 2 + 1 {
                return Err(Error::new(
                    span.clone(),
                    format!("literal does not fit {name}"),
                ));
            }
            (ty, Input::Scalar(n.wrapping_neg() & max))
        }
        Kind::Constant(n, Ty::Usize) if expected == Some(Ty::I64) => {
            if *n > i64::MAX as usize {
                return Err(Error::new(span.clone(), "literal does not fit i64"));
            }
            (Ty::I64, Input::Scalar(*n))
        }
        Kind::Constant(n, Ty::Usize) if let Some(ty @ (Ty::U32 | Ty::U64)) = expected => {
            if ty == Ty::U32 && *n > u32::MAX as usize {
                return Err(Error::new(span.clone(), "literal does not fit u32"));
            }
            (ty, Input::Scalar(*n))
        }
        Kind::Constant(n, Ty::Usize)
            if expected == Some(Ty::Int)
                || matches!(expected, Some(Ty::Union(set)) if set.contains(Scalar::Int) && !set.contains(Scalar::Usize)) =>
        {
            if *n > crate::adr_0069_compilation_targets::maximum() / 2 {
                return Err(Error::new(span.clone(), "literal does not fit Int"));
            }
            (Ty::Int, Input::Scalar(*n))
        }
        Kind::Constant(n, Ty::Usize) if *n > crate::adr_0069_compilation_targets::maximum() => {
            return Err(Error::new(
                span.clone(),
                format!(
                    "{n} does not fit usize, largest value is {}",
                    crate::adr_0069_compilation_targets::maximum()
                ),
            ));
        }
        Kind::Constant(value, ty) => (*ty, Input::Scalar(*value)),
        _ => {
            return Err(Error::new(
                span.clone(),
                "comptime requires a literal argument known at build time",
            ));
        }
    })
}
