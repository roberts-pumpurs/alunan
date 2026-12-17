use super::*;

impl Builder<'_> {
    pub(super) fn inspect_error(&mut self, receiver: &Expr, member: Errors) -> Result<LocalId> {
        if let Kind::Name(name) = &receiver.kind {
            let (id, _) = self.lookup(name, &receiver.span)?;
            if self.ty(id) == Ty::BorrowedError(member) {
                return Ok(id);
            }
            if self.ty(id) == Ty::Error(member) {
                self.emit(Ty::Unit, Op::CheckLive(id), &receiver.span);
                return Ok(id);
            }
        }
        self.expect(receiver, Ty::Error(member))
    }

    pub(super) fn map_error(
        &mut self,
        receiver: &Expr,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let [constructor] = args else {
            return Err(Error::new(
                span.clone(),
                "mapErr expects one enum constructor",
            ));
        };
        let Kind::Member(family, variant) = &constructor.kind else {
            return Err(Error::new(
                constructor.span.clone(),
                "expected an enum constructor such as SearchError.Read",
            ));
        };
        let Kind::Name(family) = &family.kind else {
            return Err(Error::new(
                constructor.span.clone(),
                "expected an enum type name",
            ));
        };
        let c = recover::Constructor::resolve(
            &self.defs.aliases,
            family,
            variant,
            &constructor.span,
            None,
        )?;
        let value = self.expr(receiver)?;
        let Ty::Result(ok, errors) = self.ty(value) else {
            return Err(Error::new(
                receiver.span.clone(),
                "mapErr requires a Result value",
            ));
        };
        if matches!(ok, ResultShape::Recovery(..)) {
            return Err(Error::new(
                receiver.span.clone(),
                "match Err((owner, error)) to preserve the cleanup owner before mapping the error",
            ));
        }
        if c.payload.second.is_some()
            || !matches!(c.payload.first, recover::Field::Error(group) if group.contains(errors))
        {
            return Err(Error::new(
                constructor.span.clone(),
                format!(
                    "{family}.{variant} expects {}, found {}",
                    c.payload.name(&self.defs.aliases),
                    errors.name(&self.defs.aliases)
                ),
            ));
        }
        self.defs
            .aliases
            .check_error_type(c.member, &constructor.span)?;
        Ok((Ty::Result(ok, c.member), Op::WrapError(value, c)))
    }

    pub(super) fn error_constructor(
        &mut self,
        arg: &Expr,
        expected: Option<(ResultShape, Errors)>,
    ) -> Result<Option<(Errors, Op)>> {
        self.construct_error(arg, expected, Self::error_field)
    }

    fn construct_error(
        &mut self,
        arg: &Expr,
        expected: Option<(ResultShape, Errors)>,
        mut check: impl FnMut(&mut Self, &Expr, Ty) -> Result<LocalId>,
    ) -> Result<Option<(Errors, Op)>> {
        let Kind::Method(receiver, variant, values) = &arg.kind else {
            return Ok(None);
        };
        let Kind::Name(family) = &receiver.kind else {
            return Ok(None);
        };
        let c = recover::Constructor::resolve(
            &self.defs.aliases,
            family,
            variant,
            &arg.span,
            expected.map(|(_, errors)| errors),
        )?;
        if values.len() != c.payload.arity() {
            return Err(Error::new(
                arg.span.clone(),
                format!(
                    "{family}.{variant} expects {} payload values",
                    c.payload.arity()
                ),
            ));
        }
        let mut field = |i: usize| {
            let ty = match c.payload.field(i) {
                recover::Field::Value(set) => set.shape().ty(),
                recover::Field::Record(record) => Ty::Record(record),
                recover::Field::Error(errors)
                    if i == 1
                        && let Some((ResultShape::Recovery(record, _), _)) = expected =>
                {
                    Ty::RecoveryPair(record, errors)
                }
                recover::Field::Error(errors) => Ty::Error(errors),
                recover::Field::Owner(_) => expected
                    .ok_or_else(|| {
                        Error::new(
                            arg.span.clone(),
                            "a cleanup owner requires an enclosing Result",
                        )
                    })?
                    .0
                    .ty(),
            };
            check(self, &values[i], ty).map_err(|error| {
                error.related(
                    arg.span.clone(),
                    format!(
                        "{family}.{variant} field {} requires {}",
                        i + 1,
                        ty.name(&self.defs.aliases)
                    ),
                )
            })
        };
        let first = field(0)?;
        let op = if c.payload.second.is_some() {
            let second = field(1)?;
            Op::PairError([first, second], c)
        } else if matches!(
            c.payload.first,
            recover::Field::Value(_) | recover::Field::Record(_)
        ) {
            Op::ScalarError(first, c)
        } else {
            Op::WrapError(first, c)
        };
        Ok(Some((c.member, op)))
    }

    // A formal allocator slot cannot be compared to a slot in the caller.
    // Bind it from the first owner, then check every later field against it.
    pub(super) fn inline_finish(
        &mut self,
        payload: &Expr,
        shape: ResultShape,
        errors: Errors,
    ) -> Result<(Option<usize>, Op)> {
        let mut brand = None;
        let result =
            self.construct_error(payload, Some((shape, errors)), |builder, field, ty| {
                if let Some(id) = brand {
                    return builder.error_field(field, crate::identity::substitute(ty, |_| id));
                }
                if !ty.owns_resource() {
                    return builder.error_field(field, ty);
                }
                let value = if matches!(ty, Ty::RecoveryPair(..)) {
                    let (actual, op) = builder.retry_error(field, ty)?;
                    builder.emit(actual, op, &field.span)
                } else {
                    builder.expr(field)?
                };
                let actual = builder.ty(value);
                brand = crate::identity::parameter(actual);
                if brand.is_none_or(|id| crate::identity::substitute(ty, |_| id) != actual) {
                    return Err(Error::new(
                        field.span.clone(),
                        format!(
                            "expected {}, found {}",
                            ty.name(&builder.defs.aliases),
                            actual.name(&builder.defs.aliases)
                        ),
                    ));
                }
                Ok(value)
            })?;
        let Some((member, op)) = result else {
            let error = self.error_field(payload, Ty::Error(errors))?;
            return Ok((None, Op::Copy(error)));
        };
        if !errors.contains(member) {
            return Err(Error::new(
                payload.span.clone(),
                format!("invalid error for {}", errors.name(&self.defs.aliases)),
            ));
        }
        Ok((brand, op))
    }

    // A retry error fixes the allocator, even when it is the only
    // argument of a generic call. Compare in the caller's namespace.
    pub(super) fn retry_error(&mut self, payload: &Expr, result: Ty) -> Result<(Ty, Op)> {
        let (Ty::Result(ResultShape::Recovery(record, _), errors)
        | Ty::RecoveryPair(record, errors)) = result
        else {
            unreachable!("retry error requires a recovery result or pair")
        };
        let (source, expected, reason) = match &payload.kind {
            Kind::Move(_) => (payload, Ty::RecoveryPair(record, errors), None),
            Kind::Pair(owner, reason) => (owner.as_ref(), Ty::Record(record), Some(reason)),
            _ => {
                return Err(Error::new(
                    payload.span.clone(),
                    "return the cleanup owner with Err((move owner, error))",
                ));
            }
        };
        let owner = self.expr(source)?;
        let actual = self.ty(owner);
        let Some(brand) = crate::identity::parameter(actual) else {
            return Err(self.mismatch(&source.span, expected, actual));
        };
        let expected = crate::identity::substitute(expected, |_| brand);
        if actual != expected {
            return Err(self.mismatch(&source.span, expected, actual));
        }
        let op = if let Some(reason) = reason {
            let code = self.error_field(reason, Ty::Error(errors))?;
            Op::Recovery([owner, code])
        } else {
            Op::Take(owner)
        };
        Ok((crate::identity::substitute(result, |_| brand), op))
    }

    // A fieldless value is a copyable ordinal. An error also carries its
    // declaration tag, including when a wrapper accepts several families.
    pub(super) fn error_local(&mut self, value: &Expr) -> Result<LocalId> {
        let id = self.expr(value)?;
        let Ty::Enum(family) = self.ty(id) else {
            return Ok(id);
        };
        let member = self.defs.aliases.enum_member(family);
        Ok(self.emit(Ty::Error(member), Op::EnumError(id, member), &value.span))
    }

    pub(super) fn error_field(&mut self, value: &Expr, ty: Ty) -> Result<LocalId> {
        if let Ty::RecoveryPair(record, errors) = ty
            && let Kind::Pair(owner, reason) = &value.kind
        {
            let owner = self.expect(owner, Ty::Record(record))?;
            let reason = self.error_field(reason, Ty::Error(errors))?;
            return Ok(self.emit(ty, Op::Recovery([owner, reason]), &value.span));
        }
        if let Ty::Error(error) = ty {
            if let Kind::Name(name) | Kind::Move(name) | Kind::Copy(name) = &value.kind
                && self.names.contains_key(name)
            {
                let id = self.error_local(value)?;
                if matches!(self.ty(id), Ty::Error(actual) if error.contains(actual)) {
                    return Ok(id);
                }
                return Err(self.mismatch(&value.span, ty, self.ty(id)));
            }
            if let Some((actual, op)) = self.error_constructor(value, None)? {
                if !error.contains(actual) {
                    return Err(self.mismatch(&value.span, ty, Ty::Error(actual)));
                }
                return Ok(self.emit(ty, op, &value.span));
            }
            let failure = recover::failure(&self.defs.aliases, value, error)?;
            return Ok(self.emit(ty, Op::Failure(failure), &value.span));
        }
        if !matches!(ty, Ty::Enum(_))
            && let Kind::Member(receiver, _) = &value.kind
            && let Kind::Name(family) = &receiver.kind
            && !self.names.contains_key(family)
            && let Some(actual) = self.defs.aliases.errors(family)
        {
            recover::failure(&self.defs.aliases, value, actual)?;
            return Err(self.mismatch(&value.span, ty, Ty::Error(actual)));
        }
        self.expect(value, ty)
    }
}

impl Builder<'_> {
    pub(super) fn finish(&mut self, args: &[Expr], span: &Span) -> Result<(Ty, Op)> {
        let [work, cleanup] = args else {
            return Err(Error::new(
                span.clone(),
                "finish expects two completed results",
            ));
        };
        let work = self.expr(work)?;
        let cleanup = self.expr(cleanup)?;
        let (args, success) =
            crate::adr_0018_finish::Arguments::from_results(self.ty(work), self.ty(cleanup), span)?;
        let member = self
            .defs
            .aliases
            .finish
            .intern(args, &self.defs.aliases, span)?;
        let result = Ty::Result(success, member);
        let existing = self
            .signatures
            .iter()
            .chain(self.pending.iter().map(|(s, _)| s))
            .position(|s| {
                matches!(s.result, Ty::Result(_, e) if e == member) && s.name.starts_with("finish<")
            });
        let function = if let Some(id) = existing {
            id
        } else {
            let source = args.function(&self.defs.aliases, span)?;
            let signature = super::super::resolve::scoped_signature(
                self.defs,
                source.header,
                &[],
                super::super::resolve::Scope::Library,
            )?;
            let id = self.signatures.len() + self.pending.len();
            self.pending
                .push((signature, PendingBody::Library(source.body)));
            id
        };
        Ok((
            result,
            Op::Call(
                Target::Function(Call {
                    function,
                    providers: vec![],
                }),
                vec![work, cleanup],
                None,
            ),
        ))
    }
}
