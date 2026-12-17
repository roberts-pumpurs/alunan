use super::*;
use crate::adr_0031_grant_identity::FileScope;
use crate::adr_0035_library_policies::{Field, Requirement};
use crate::syntax::FieldInit;

fn require_projection(field: &Field, site: &Span) -> Result<()> {
    if matches!(field.ty, Ty::Record(_) | Ty::Union(_)) {
        let name = &field.name;
        return Err(Error::new(
            site.clone(),
            format!(
                "cannot copy field `{name}` implicitly, split the struct with `let {{ {name}, ..rest }} = move value`"
            ),
        ));
    }
    Ok(())
}

impl Builder<'_> {
    pub(super) fn construct(
        &mut self,
        name: &str,
        fields: &[FieldInit],
        span: &Span,
        expected: Option<Ty>,
    ) -> Result<(Ty, Op)> {
        if self.defs.aliases.capabilities.lookup(name).is_some() {
            return Err(Error::new(
                span.clone(),
                format!("only the host can issue {name}, take a borrowed capability parameter"),
            ));
        }
        let aliases = &self.defs.aliases;
        let mut inferred = Vec::new();
        let mut record = if let Some(template) = aliases.generic_records.get(name) {
            if let Some(Ty::Record(record)) =
                expected.filter(|ty| template.arguments(*ty).is_some())
            {
                record
            } else {
                let mut args = vec![None; template.parameters.len()];
                for field in fields {
                    let Some((_, pattern)) =
                        template.fields.iter().find(|(f, _)| f.name == field.name)
                    else {
                        return Err(Error::new(
                            field.span.clone(),
                            format!("{name} has no field `{}`", field.name),
                        ));
                    };
                    let value =
                        self.expr_with_type(&field.value, pattern.substitute(aliases, &args)?)?;
                    pattern.infer(aliases, &mut args, self.ty(value), &field.value.span)?;
                    inferred.push(value);
                }
                let types = args
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| {
                        Error::new(
                            span.clone(),
                            format!("missing field to infer type arguments for {name}"),
                        )
                    })?;
                template.instantiate(aliases, &types)?
            }
        } else {
            aliases
                .record(name)
                .ok_or_else(|| Error::new(span.clone(), format!("unknown struct `{name}`")))?
        };
        let mut inferred = inferred.into_iter();
        let decl = self.defs.aliases.records.get(record);
        // Evaluate expressions in source order. The finished value uses
        // declaration order so every caller agrees on the layout.
        let mut values = vec![None; record.width];
        let mut brands = [None; 2];
        let mut files = [None; 2];
        for FieldInit { name, span, value } in fields {
            let index = decl.index(name, span)?;
            if values[index].is_some() {
                return Err(Error::new(
                    span.clone(),
                    format!("duplicate field `{name}` in {}", decl.name),
                ));
            }
            let field = &decl.fields[index];
            let input = if let Some(id) = inferred.next() {
                id
            } else if field.ty.owns_file() {
                let id = self.expr(value)?;
                let actual = self.ty(id);
                let Some(scope) = actual.file_scopes().next() else {
                    return Err(self.mismatch(&value.span, field.ty, actual));
                };
                let declared = field.ty.file_scopes().next().unwrap();
                let bound = *files[declared.record_slot()].get_or_insert(scope);
                let expected = field.ty.map_file(|declared| FileScope {
                    read_only: declared.read_only,
                    ..bound
                });
                if declared.grant.is_some() && scope.grant.is_none() {
                    return Err(Error::new(
                        value.span.clone(),
                        "expected a file with a known grant",
                    ));
                }
                if actual != expected {
                    return Err(self.mismatch(&value.span, expected, actual));
                }
                id
            } else if field.ty.holds_buffer() {
                let id = self.expr(value)?;
                let actual = self.ty(id);
                let Some(got) = crate::identity::parameter(actual) else {
                    return Err(self.mismatch(&value.span, field.ty, actual));
                };
                let expected =
                    crate::identity::substitute(field.ty, |slot| *brands[slot].get_or_insert(got));
                if actual != expected {
                    return Err(self.mismatch(&value.span, expected, actual));
                }
                id
            } else {
                self.expect(value, field.ty)?
            };
            self.require_field(&field.requirement, input, &value.span);
            values[index] = Some(input);
        }
        if let Some(i) = values.iter().position(Option::is_none) {
            return Err(Error::new(
                span.clone(),
                format!("missing field `{}` in {}", decl.fields[i].name, decl.name),
            )
            .related(decl.span.clone(), "struct declared here"));
        }
        record.brands = brands;
        record.files = files;
        Ok((
            Ty::Record(record),
            Op::Record(values.into_iter().flatten().collect()),
        ))
    }

    fn require_field(&mut self, requirement: &Option<Requirement>, value: LocalId, site: &Span) {
        match requirement {
            Some(Requirement::Bound(contract)) => {
                let proof = self.emit(
                    Ty::Unit,
                    Op::CheckLimit(value, contract.bound.bind(&[])),
                    site,
                );
                self.body.limit_sites.insert(proof, contract.site.clone());
            }
            Some(Requirement::Predicate(index)) => {
                self.emit(
                    Ty::Unit,
                    Op::CheckPredicate(value, *index, PredicateSite::Value),
                    site,
                );
            }
            None => {}
        }
    }

    pub(super) fn project(&mut self, base: &Expr, field: &str, span: &Span) -> Result<LocalId> {
        if let Kind::Move(name) = &base.kind {
            return Err(Error::new(
                span.clone(),
                format!(
                    "cannot move a single field, use `let {{ {field}, ..rest }} = move {name}`"
                ),
            ));
        }
        let id = if let Kind::Name(name) = &base.kind {
            if let Some(parameter) = self.function.policy.as_ref().filter(|p| p.name == *name) {
                // Each constant is immutable across every path. Make one
                // definition dominate all reads so a length guard on
                // S.prefix also proves the following S.prefix[i].
                if let Some(&value) = self.policy_values.get(field) {
                    return Ok(value);
                }
                let op = self.defs.constants.projection(parameter, field, span)?;
                let dest = self.local(Ty::Bytes);
                self.body.blocks[self.body.entry].instructions.insert(
                    0,
                    Instruction {
                        dest,
                        op,
                        site: self.body.sites.record(span),
                    },
                );
                self.policy_values.insert(field.to_owned(), dest);
                return Ok(dest);
            }
            if !self.names.contains_key(name)
                && let Some(record) = self.defs.aliases.record(name)
                && let Some(bytes) = self.defs.constants.get(record, field, span)?
            {
                return Ok(self.emit(Ty::Bytes, Op::Bytes(bytes), span));
            }
            self.binding_info(name, &base.span)?.0
        } else {
            self.expr(base)?
        };
        let (Ty::Record(record) | Ty::SelfRef(record, _) | Ty::Fields(record, _)) = self.ty(id)
        else {
            return Err(Error::new(
                span.clone(),
                "expected a struct field or an operation call",
            ));
        };
        let decl = self.defs.aliases.records.get(record);
        let index = decl.index(field, span)?;
        crate::ownership::check(
            &self.loans,
            self.held.field(id, index),
            Access::Shared,
            field,
            span,
        )?;
        require_projection(&decl.fields[index], &base.span)?;
        if decl.fields[index].ty.owns_resource() {
            let owned = if decl.fields[index].ty.owns_file() {
                "a file"
            } else {
                "storage"
            };
            return Err(Error::new(
                span.clone(),
                format!(
                    "field `{field}` owns {owned}, split the struct with `let {{ {field}, ..rest }} = move ...`"
                ),
            ));
        }
        let (alias, original) = self.held.project(id, index);
        Ok(self.field_value(alias, original, &decl.fields[index], span))
    }

    pub(super) fn field_value(
        &mut self,
        id: LocalId,
        index: usize,
        field: &Field,
        span: &Span,
    ) -> LocalId {
        let ty = crate::identity::substitute(field.ty, |slot| {
            self.ty(id).record().unwrap().brands[slot].unwrap()
        });
        let ty =
            ty.map_file(|scope| self.ty(id).record().unwrap().files[scope.record_slot()].unwrap());
        let value = self.emit(ty, Op::Field(id, index), span);
        if let Some(Requirement::Bound(contract)) = &field.requirement {
            self.emit(
                Ty::Unit,
                Op::AssumeLimit(value, contract.bound.bind(&[])),
                span,
            );
        }
        value
    }

    pub(super) fn split_record(
        &mut self,
        fields: &[(String, Span)],
        rest: Option<&(String, Span)>,
        expr: &Expr,
        span: &Span,
    ) -> Result<()> {
        use crate::adr_0021_typed_remainders::Selection;
        let borrow = match &expr.kind {
            Kind::Shared(name) => Some((name, Access::Shared)),
            Kind::Borrow(name) => Some((name, Access::Exclusive)),
            _ => None,
        };
        let (input, mutable) = if let Some((name, _)) = borrow {
            self.binding_info(name, &expr.span)?
        } else {
            (self.expr(expr)?, false)
        };
        let record = match self.ty(input) {
            Ty::Record(record) => record,
            Ty::SelfRef(record, _) | Ty::Fields(record, _) if borrow.is_some() => record,
            _ => return Err(Error::new(expr.span.clone(), "expected a struct to split")),
        };
        let records = &self.defs.aliases.records;
        let decl = records.get(record);
        if decl.positional {
            return Err(Error::new(
                span.clone(),
                "split an owned pair with let (left, right) = move pair",
            ));
        }
        let remainder = records.select(record, Selection::Without, fields)?;
        if rest.is_none() && remainder.width != 0 {
            let first = &records.get(remainder).fields[0];
            return Err(Error::new(
                span.clone(),
                format!(
                    "missing field `{}`, bind all remaining fields with `..rest`",
                    first.name
                ),
            ));
        }
        if let Some((name, site)) = rest
            && name == "_"
            && borrow.is_none()
            && Ty::Record(remainder).owns_resource()
        {
            return Err(Error::new(
                site.clone(),
                "a wildcard cannot abandon an owned remainder",
            ));
        }
        let rest = rest.filter(|(name, _)| name != "_");
        for (name, site) in fields.iter().chain(rest) {
            self.binding(name, site)?;
            if self.names.contains_key(name)
                || self.callback(name).is_some()
                || (rest.is_some_and(|(r, _)| r == name) && fields.iter().any(|(f, _)| f == name))
            {
                return Err(Error::new(
                    site.clone(),
                    format!("duplicate binding `{name}`"),
                ));
            }
        }
        if let Some((_, access)) = borrow {
            if fields.is_empty() {
                let Some((name, _)) = rest else {
                    return Err(Error::new(
                        span.clone(),
                        "name at least one field to borrow",
                    ));
                };
                if !matches!(self.ty(input), Ty::Fields(..)) {
                    let whole = self.borrow_record(expr)?.unwrap();
                    self.names.insert(name.clone(), (whole, false));
                    return Ok(());
                }
            }
            for (name, site) in fields {
                let i = decl.index(name, site)?;
                let alias = self.borrow_field(input, mutable, i, access, site)?;
                self.names.insert(name.clone(), (alias, false));
            }
            if let Some((name, site)) = rest {
                let mut references = Vec::with_capacity(remainder.width);
                for field in &records.get(remainder).fields {
                    let i = decl.position(field).unwrap();
                    references.push(self.borrow_field(input, mutable, i, access, site)?);
                }
                let writes = if access == Access::Exclusive {
                    self.defs
                        .aliases
                        .writes
                        .intern((0..remainder.width).collect())
                } else {
                    None
                };
                let group = self.local(Ty::Fields(remainder, writes));
                self.held.group(group, input, references);
                self.names.insert(name.clone(), (group, false));
            }
            return Ok(());
        }
        let mut remaining = Vec::new();
        for (i, field) in decl.fields.iter().enumerate() {
            if let Some((name, site)) = fields.iter().find(|(name, _)| name == &field.name) {
                let value = self.field_value(input, i, field, site);
                self.names.insert(name.clone(), (value, false));
            } else if rest.is_some() {
                remaining.push(self.field_value(input, i, field, span));
            }
        }
        if let Some((name, site)) = rest {
            let value = self.emit(Ty::Record(remainder), Op::Record(remaining), site);
            self.names.insert(name.clone(), (value, false));
        }
        Ok(())
    }
}

impl Builder<'_> {
    pub(super) fn check_field(
        &self,
        id: LocalId,
        mutable: bool,
        i: usize,
        access: Access,
        site: &Span,
    ) -> Result<()> {
        let ty = self.ty(id);
        let aliases = &self.defs.aliases;
        let decl = aliases.records.get(ty.record().unwrap());
        let field = &decl.fields[i].name;
        if access == Access::Exclusive
            && !(mutable && matches!(ty, Ty::Record(_)))
            && aliases.writes.access(ty.writes(), i) != Access::Exclusive
        {
            if decl.positional {
                return Err(Error::new(
                    site.clone(),
                    if matches!(ty, Ty::Record(_)) {
                        "borrowing this pair exclusively requires a mutable owner, declare it with `let mut`"
                    } else {
                        "cannot borrow a shared pair exclusively, take the original reference with `&mut`"
                    },
                ));
            }
            return Err(Error::new(
                site.clone(),
                format!(
                    "writing `{field}` requires a mutable binding or `&mut {field}` permission"
                ),
            ));
        }
        crate::ownership::check(&self.loans, self.held.field(id, i), access, field, site)
    }

    pub(super) fn store_field(
        &mut self,
        base: &Expr,
        field: &str,
        rhs: &Expr,
        update: Option<Binary>,
        site: &Span,
    ) -> Result<()> {
        let Kind::Name(name) = &base.kind else {
            return Err(Error::new(
                site.clone(),
                "write through a named struct or receiver",
            ));
        };
        let (id, mutable) = self.binding_info(name, site)?;
        let (Ty::Record(record) | Ty::SelfRef(record, _) | Ty::Fields(record, _)) = self.ty(id)
        else {
            return Err(Error::new(site.clone(), "expected a struct or receiver"));
        };
        let decl = self.defs.aliases.records.get(record);
        let i = decl.index(field, site)?;
        self.check_field(id, mutable, i, Access::Exclusive, site)?;
        self.write_scalar(id, i, rhs, update, site)
    }

    pub(super) fn write_scalar(
        &mut self,
        id: LocalId,
        i: usize,
        rhs: &Expr,
        update: Option<Binary>,
        site: &Span,
    ) -> Result<()> {
        let (id, i) = self.held.project(id, i);
        let record = self.ty(self.held.root(id)).record().unwrap();
        let decl = self.defs.aliases.records.get(record);
        let field = &decl.fields[i];
        let value = self.scalar_update(field.ty, rhs, update, site, |builder| {
            builder.field_value(id, i, field, site)
        })?;
        self.require_field(&field.requirement, value, site);
        self.emit(Ty::Unit, Op::StoreField(id, i, value), site);
        Ok(())
    }

    pub(super) fn lend_fields(&mut self, arg: &Expr, target: Ty) -> Result<LocalId> {
        let site = &arg.span;
        let (Kind::Shared(name) | Kind::Name(name) | Kind::Borrow(name)) = &arg.kind else {
            return Err(Error::new(site.clone(), "borrow the struct with `&`"));
        };
        let (id, mutable) = self.binding_info(name, site)?;
        let ty = self.ty(id);
        if target.writes().is_some()
            && (matches!(arg.kind, Kind::Shared(_))
                || matches!(ty, Ty::Record(_)) && !matches!(arg.kind, Kind::Borrow(_)))
        {
            return Err(Error::new(
                site.clone(),
                "borrow the mutable fields with `&mut`",
            ));
        }
        if target.writes().is_none()
            && (matches!(arg.kind, Kind::Borrow(_))
                || matches!(ty, Ty::Record(_)) && !matches!(arg.kind, Kind::Shared(_)))
        {
            return Err(Error::new(site.clone(), "borrow the struct with `&`"));
        }
        self.lend_receiver(id, mutable, target, site)
    }

    pub(super) fn method_receiver(&mut self, arg: &Expr, target: Ty) -> Result<LocalId> {
        let site = &arg.span;
        match &arg.kind {
            Kind::Name(local) => {
                let (id, mutable) = self.binding_info(local, site)?;
                self.lend_receiver(id, mutable, target, site)
            }
            Kind::Member(base, member) if let Kind::Name(local) = &base.kind => {
                let (id, mutable) = self.binding_info(local, site)?;
                let record = self.ty(id).record().unwrap();
                let i = self.defs.aliases.records.get(record).index(member, site)?;
                self.lend_call_field(id, mutable, i, Access::Exclusive, site)?;
                let (alias, index) = self.held.project(id, i);
                Ok(self.emit(target, Op::FieldAddress(alias, index), site))
            }
            _ => unreachable!("resolved record receiver"),
        }
    }

    fn lend_call_field(
        &mut self,
        id: LocalId,
        mutable: bool,
        field: usize,
        access: Access,
        site: &Span,
    ) -> Result<()> {
        self.check_field(id, mutable, field, access, site)?;
        self.loans.push(Loan {
            place: self.held.field(id, field),
            access,
            span: site.clone(),
        });
        Ok(())
    }

    pub(super) fn lend_receiver(
        &mut self,
        id: LocalId,
        mutable: bool,
        mut target: Ty,
        site: &Span,
    ) -> Result<LocalId> {
        let ty = self.ty(id);
        let (Ty::Record(source) | Ty::SelfRef(source, _) | Ty::Fields(source, _)) = ty else {
            return Err(Error::new(site.clone(), "expected a struct receiver"));
        };
        let indices =
            crate::adr_0022_receiver_fields::indices(&self.defs.aliases, source, target, site)
                .map_err(|error| {
                    if let Some(origin) = self
                        .body
                        .blocks
                        .values()
                        .flat_map(|b| &b.instructions)
                        .find(|i| i.dest == id && matches!(i.op, Op::Record(_)))
                    {
                        error.related(
                            self.body.sites[origin.site].clone(),
                            "receiver constructed here",
                        )
                    } else {
                        error
                    }
                })?;
        for (i, &field) in indices.iter().enumerate() {
            let access = self.defs.aliases.writes.access(target.writes(), i);
            self.lend_call_field(id, mutable, field, access, site)?;
        }
        let op = match target {
            Ty::SelfRef(r, _) => {
                if r.id != source.id || matches!(ty, Ty::Fields(..)) {
                    return Err(Error::new(
                        site.clone(),
                        format!(
                            "expected the whole receiver {}",
                            target.name(&self.defs.aliases)
                        ),
                    ));
                }
                Op::Copy(id)
            }
            Ty::Fields(..) => Op::LendFields(id, indices),
            _ => unreachable!(),
        };
        if let Ty::SelfRef(r, _) | Ty::Fields(r, _) = &mut target
            && r.has_storage()
        {
            if !source.has_storage() {
                return Err(Error::new(
                    site.clone(),
                    "name the allocator identity on the incoming struct permission before forwarding it",
                ));
            }
            r.brands = r.selected_brands(source.brands);
        }
        Ok(self.emit(target, op, site))
    }

    pub(super) fn inherent_method<'a>(
        &self,
        receiver: &'a Expr,
        name: &str,
    ) -> Result<Option<(usize, Option<&'a Expr>)>> {
        use crate::adr_0022_receiver_fields::MethodRoot;
        let aliases = &self.defs.aliases;
        let root = match &receiver.kind {
            Kind::Name(local) => match self.names.get(local) {
                Some(&(id, _)) => match self.ty(id) {
                    Ty::Record(r) | Ty::Fields(r, _) | Ty::SelfRef(r, _) => {
                        MethodRoot::Record(aliases.records.get(r).root)
                    }
                    Ty::Enum(id) => MethodRoot::Enum(id),
                    _ => return Ok(None),
                },
                None => match aliases.record(local) {
                    Some(r) => MethodRoot::Record(r.id),
                    None => return Ok(None),
                },
            },
            Kind::Member(base, member) => {
                let Kind::Name(local) = &base.kind else {
                    return Ok(None);
                };
                if let Some(&(id, _)) = self.names.get(local) {
                    let (Ty::Record(r) | Ty::Fields(r, _) | Ty::SelfRef(r, _)) = self.ty(id) else {
                        return Ok(None);
                    };
                    let decl = aliases.records.get(r);
                    let Some(field) = decl.fields.iter().find(|f| f.name == *member) else {
                        return Ok(None);
                    };
                    match field.ty {
                        Ty::Enum(id) => MethodRoot::Enum(id),
                        Ty::Record(inner) if name == "next" && !field.ty.owns_resource() => {
                            MethodRoot::Record(inner.id)
                        }
                        _ => return Ok(None),
                    }
                } else if let Some(id) = aliases.value_enum(local) {
                    MethodRoot::Enum(id)
                } else {
                    return Ok(None);
                }
            }
            _ => return Ok(None),
        };
        let Some(method) = self
            .defs
            .methods
            .iter()
            .find(|m| m.root == root && m.name == name)
        else {
            return Ok(None);
        };
        if !method.scope.contains(&receiver.span.start) {
            return Err(
                Error::new(receiver.span.clone(), format!("method `{name}` is private")).related(
                    self.signatures[method.function].span.clone(),
                    "method declared here",
                ),
            );
        }
        let signature = &self.signatures[method.function];
        let argument = match (root, &receiver.kind) {
            (MethodRoot::Enum(_), _) => Some(receiver),
            (MethodRoot::Record(_), Kind::Member(..))
                if signature.has_only_mut_self()
                    && matches!(
                        signature.result,
                        Ty::Optional(OptionItem::U8) | Ty::Result(ResultShape::OptionalByte, _)
                    ) =>
            {
                Some(receiver)
            }
            (MethodRoot::Record(_), Kind::Name(local)) => {
                crate::adr_0019_cleanup_ownership::receiver(
                    signature,
                    local,
                    receiver,
                    self.names.contains_key(local),
                )?
            }
            _ => return Ok(None),
        };
        Ok(Some((method.function, argument)))
    }
}

impl Builder<'_> {
    pub(super) fn borrow_record(&mut self, expr: &Expr) -> Result<Option<LocalId>> {
        let (base, field) = match &expr.kind {
            Kind::Member(base, field) if field != "ptr" => (base.as_ref(), Some(field)),
            _ => (expr, None),
        };
        let (name, access) = match &base.kind {
            Kind::Shared(name) => (name, Access::Shared),
            Kind::Borrow(name) => (name, Access::Exclusive),
            _ => return Ok(None),
        };
        let site = &expr.span;
        let (id, mutable) = self.binding_info(name, site)?;
        let (Ty::Record(record) | Ty::SelfRef(record, _) | Ty::Fields(record, _)) = self.ty(id)
        else {
            return Ok(None);
        };
        let decl = self.defs.aliases.records.get(record);
        if let Some(field) = field {
            let i = decl.index(field, site)?;
            return self.borrow_field(id, mutable, i, access, site).map(Some);
        }
        let root = self.held.root(id);
        if matches!(self.ty(id), Ty::Fields(..)) {
            return Err(Error::new(
                site.clone(),
                "cannot borrow the whole struct through a partial receiver",
            ));
        }
        for i in 0..record.width {
            self.check_field(id, mutable, i, access, site)?;
        }
        let writes = if access == Access::Exclusive {
            self.defs.aliases.writes.intern((0..record.width).collect())
        } else {
            None
        };
        Ok(Some(self.hold(
            id,
            Ty::SelfRef(record, writes),
            Place::whole(root),
            access,
            site,
        )))
    }

    pub(super) fn borrow_field(
        &mut self,
        id: LocalId,
        mutable: bool,
        i: usize,
        access: Access,
        site: &Span,
    ) -> Result<LocalId> {
        self.check_field(id, mutable, i, access, site)?;
        let (id, i) = self.held.project(id, i);
        let place = Place::field(self.held.root(id), i);
        Ok(self.hold(id, Ty::FieldRef, place, access, site))
    }

    pub(super) fn hold(
        &mut self,
        id: LocalId,
        ty: Ty,
        place: Place,
        access: Access,
        site: &Span,
    ) -> LocalId {
        let alias = self.emit(ty, Op::BorrowPlace(id), site);
        self.held.insert(
            alias,
            id,
            Loan {
                place,
                access,
                span: site.clone(),
            },
        );
        alias
    }

    pub(super) fn field_reference(
        &self,
        expr: &Expr,
        access: Access,
    ) -> Result<Option<(LocalId, usize)>> {
        let Kind::Name(name) = &expr.kind else {
            return Ok(None);
        };
        let (id, _) = self.binding_info(name, &expr.span)?;
        if let Ty::SelectedStorage(_, mode) = self.ty(id) {
            let message = if mode == Access::Exclusive {
                "use `.*.clear()`, `.*.bytes()` or `.*.asStr()` on a selected storage field"
            } else if access == Access::Exclusive {
                "cannot write through a shared field reference"
            } else {
                "cannot copy an owned field through a reference, use `.*.bytes()` or `.*.asStr()`"
            };
            return Err(Error::new(expr.span.clone(), message));
        }
        let Some(loan) = self.held.get(id) else {
            return Ok(None);
        };
        let Some(field) = loan.place.field else {
            return Ok(None);
        };
        if self.ty(id) == Ty::ResultRef {
            return Err(Error::new(
                expr.span.clone(),
                format!("inspect the borrowed result with `match &{name}`"),
            ));
        }
        if access == Access::Exclusive && loan.access != access {
            return Err(Error::new(
                expr.span.clone(),
                "cannot write through a shared field reference",
            )
            .related(loan.span.clone(), "borrowed here"));
        }
        crate::ownership::check(&self.loans, loan.place, access, name, &expr.span)?;
        Ok(Some((id, field)))
    }

    pub(super) fn read_held_field(
        &mut self,
        id: LocalId,
        index: usize,
        site: &Span,
    ) -> Result<LocalId> {
        let r = self.ty(self.held.root(id)).record().unwrap();
        let decl = self.defs.aliases.records.get(r);
        require_projection(&decl.fields[index], site)?;
        if decl.fields[index].ty.owns_file() {
            return Err(Error::new(
                site.clone(),
                "cannot copy a file through a reference, split the owning struct with move",
            ));
        }
        if decl.fields[index].ty.holds_buffer() {
            return Err(Error::new(
                site.clone(),
                "cannot copy an owned field through a reference, use `.*.bytes()` or `.*.asStr()`",
            ));
        }
        Ok(self.field_value(id, index, &decl.fields[index], site))
    }

    pub(super) fn storage_field(
        &self,
        receiver: &Expr,
        access: Access,
        explicit_borrow: bool,
    ) -> Result<Option<(Place, View)>> {
        let (id, index) = match &receiver.kind {
            Kind::Member(base, field) => {
                let name = match (&base.kind, explicit_borrow) {
                    (Kind::Name(name), false) | (Kind::Borrow(name), true) => name,
                    _ => return Ok(None),
                };
                if !self.names.contains_key(name) {
                    return Ok(None);
                }
                let (id, mutable) = self.binding_info(name, &base.span)?;
                let Some(record) = self.ty(id).record() else {
                    return Ok(None);
                };
                let idx = self
                    .defs
                    .aliases
                    .records
                    .get(record)
                    .index(field, &receiver.span)?;
                self.check_field(id, mutable, idx, access, &receiver.span)?;
                self.held.project(id, idx)
            }
            Kind::Deref(reference) => {
                let borrowed;
                let reference = if explicit_borrow {
                    let Kind::Borrow(name) = &reference.kind else {
                        return Ok(None);
                    };
                    borrowed = Expr {
                        kind: Kind::Name(name.clone()),
                        span: reference.span.clone(),
                    };
                    &borrowed
                } else {
                    reference.as_ref()
                };
                let Some(place) = self.field_reference(reference, access)? else {
                    return Ok(None);
                };
                place
            }
            _ => return Ok(None),
        };
        let record = self.ty(self.held.root(id)).record().unwrap();
        let Ty::Buffer(storage) = self.defs.aliases.records.get(record).fields[index].ty else {
            return Ok(None);
        };
        Ok(Some((Place::field(id, index), storage.view)))
    }

    pub(super) fn storage_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        site: &Span,
    ) -> Result<Option<(Ty, Op)>> {
        let access = if method == "clear" {
            Access::Exclusive
        } else {
            Access::Shared
        };
        let reference = match &receiver.kind {
            Kind::Deref(reference) => reference.as_ref(),
            _ => receiver,
        };
        let (op, view) = if let Kind::Name(name) = &reference.kind
            && let Some(&(id, _)) = self.names.get(name)
            && let Ty::SelectedStorage(view, mode) = self.ty(id)
        {
            if access == Access::Exclusive && mode != access {
                return Err(Error::new(
                    site.clone(),
                    "cannot write through a shared field reference",
                ));
            }
            if !matches!(receiver.kind, Kind::Deref(_)) {
                if method == "clear" {
                    return Err(Error::new(
                        site.clone(),
                        format!("use `{name}.*.clear()` to clear the borrowed field"),
                    ));
                }
                let read = match view {
                    View::Bytes => "bytes",
                    View::Text => "asStr",
                };
                return Err(Error::new(
                    site.clone(),
                    format!(
                        "use `{name}.*.{read}()` or `{name}.*.len()` to read the borrowed field"
                    ),
                ));
            }
            if method == "clear" {
                return Ok(Some((Ty::Unit, Op::Clear(Place::whole(id)))));
            }
            if mode == Access::Exclusive {
                (Op::BufferView(id), view)
            } else {
                if method == "len" {
                    return Ok(Some((Ty::Usize, Op::Len(id))));
                }
                (Op::Copy(id), view)
            }
        } else {
            let Some((place, view)) = self.storage_field(receiver, access, false)? else {
                return Ok(None);
            };
            if method == "clear" {
                return Ok(Some((Ty::Unit, Op::Clear(place))));
            }
            (Op::FieldView(place.local, place.field.unwrap()), view)
        };

        let ty = view.ty();
        Ok(Some(match (method, ty) {
            ("len", _) => (Ty::Usize, Op::Len(self.emit(ty, op, site))),
            ("bytes", Ty::Bytes) | ("asStr", Ty::Text) => (ty, op),
            _ => {
                return Err(Error::new(
                    site.clone(),
                    format!("invalid {} method `{method}`", view.owner_name()),
                ));
            }
        }))
    }
}

impl Builder<'_> {
    pub(super) fn scalar_update(
        &mut self,
        ty: Ty,
        rhs: &Expr,
        update: Option<Binary>,
        site: &Span,
        load: impl FnOnce(&mut Self) -> LocalId,
    ) -> Result<LocalId> {
        if !matches!(
            ty,
            Ty::Usize
                | Ty::U32
                | Ty::U64
                | Ty::I64
                | Ty::Float
                | Ty::Int
                | Ty::U8
                | Ty::Bool
                | Ty::Enum(_)
        ) {
            return Err(Error::new(
                site.clone(),
                "field assignment currently requires a scalar",
            ));
        }
        if update.is_some() && !ty.is_counter() {
            return Err(Error::new(
                site.clone(),
                "expected a usize, u32 or u64 counter",
            ));
        }
        let value = self.expect(rhs, ty)?;
        if let Some(op) = update {
            let current = load(self);
            Ok(self.emit(
                ty,
                Op::Binary(op, current, value),
                &(site.start..rhs.span.end),
            ))
        } else {
            Ok(value)
        }
    }

    // Only a choice needs a runtime address. A named borrow with one
    // known target still disappears after loan checking.
    pub(super) fn select_field(&mut self, alias: LocalId, site: &Span) -> Result<LocalId> {
        let loan = self.held.get(alias).unwrap();
        let place = loan.place;
        let i = place.field.unwrap();
        let record = self.ty(place.local).record().unwrap();
        let field = &self.defs.aliases.records.get(record).fields[i];
        let (ty, op) = match ResultShape::from_value(field.ty) {
            Some(ResultShape::Scalar(scalar)) => (
                Ty::SelectedField(scalar, loan.access),
                Op::FieldAddress(alias, i),
            ),
            // A shared loan freezes the initialized prefix through its last
            // use. Both engines can carry that view directly across the join.
            Some(ResultShape::Buffer(storage)) if loan.access == Access::Shared => (
                Ty::SelectedStorage(storage.view, loan.access),
                Op::FieldView(alias, i),
            ),
            Some(ResultShape::Buffer(storage)) => (
                Ty::SelectedStorage(storage.view, loan.access),
                Op::FieldAddress(alias, i),
            ),
            _ => {
                return Err(Error::new(
                    site.clone(),
                    "select a scalar, Buffer or String field",
                ));
            }
        };
        let id = self.emit(ty, op, site);
        self.selections.entry(id).or_default().insert(place);
        Ok(id)
    }

    pub(super) fn store_selected(
        &mut self,
        id: LocalId,
        ty: Ty,
        rhs: &Expr,
        update: Option<Binary>,
        site: &Span,
    ) -> Result<()> {
        let value = self.scalar_update(ty, rhs, update, site, |builder| {
            builder.emit(ty, Op::LoadRef(id), site)
        })?;
        // A store must preserve every possible destination's contract.
        // The value through the reference is known, but a subsequent
        // read by field name may still see that field's previous value.
        for place in self.selections[id].clone() {
            let index = place.field.unwrap();
            let record = self.ty(place.local).record().unwrap();
            let field = &self.defs.aliases.records.get(record).fields[index];
            self.require_field(&field.requirement, value, site);
            self.emit(Ty::Unit, Op::ForgetField(place.local, index), site);
        }
        self.emit(Ty::Unit, Op::StoreRef(id, value), site);
        Ok(())
    }

    pub(super) fn selected_field(
        &self,
        expr: &Expr,
        access: Access,
    ) -> Result<Option<(LocalId, Ty)>> {
        let Kind::Name(name) = &expr.kind else {
            return Ok(None);
        };
        let (id, _) = self.binding_info(name, &expr.span)?;
        let Ty::SelectedField(scalar, mode) = self.ty(id) else {
            return Ok(None);
        };
        if access == Access::Exclusive && mode != access {
            return Err(Error::new(
                expr.span.clone(),
                "cannot write through a shared field reference",
            ));
        }
        for &place in &self.selections[id] {
            crate::ownership::check(&self.loans, place, access, name, &expr.span)?;
        }
        Ok(Some((id, scalar.ty())))
    }

    pub(super) fn check_selected_scope(
        &self,
        view: LocalId,
        owner: LocalId,
        site: &Span,
    ) -> Result<()> {
        if self
            .selections
            .get(view)
            .is_some_and(|places| places.iter().any(|p| p.local == owner))
        {
            return Err(Error::new(
                site.clone(),
                "borrowed field would outlive the struct in this branch",
            ));
        }
        Ok(())
    }
}
