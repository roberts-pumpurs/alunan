use super::*;

impl Builder<'_> {
    pub(super) fn inspect_error(&mut self, receiver: &Expr, member: Errors) -> Result<LocalId> {
        if let Kind::Name(name) = &receiver.kind {
            let (id, _) = self.lookup(name, &receiver.span)?;
            if self.ty(id) == Ty::BorrowedError(member) {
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
        let c =
            recover::Constructor::resolve(&self.defs.aliases, family, variant, &constructor.span)?;
        let value = self.expr(receiver)?;
        let Ty::Result(ok, errors) = self.ty(value) else {
            return Err(Error::new(
                receiver.span.clone(),
                "mapErr requires a Result value",
            ));
        };
        if c.payload.second.is_some() || c.payload.first != recover::Field::Error(errors) {
            return Err(Error::new(
                constructor.span.clone(),
                format!(
                    "{family}.{variant} expects {}, found {}",
                    c.payload.name(&self.defs.aliases),
                    errors.name(&self.defs.aliases)
                ),
            ));
        }
        Ok((Ty::Result(ok, c.member), Op::WrapError(value, c)))
    }

    pub(super) fn error_constructor(&mut self, arg: &Expr) -> Result<Option<(Errors, Op)>> {
        let Kind::Method(receiver, variant, values) = &arg.kind else {
            return Ok(None);
        };
        let Kind::Name(family) = &receiver.kind else {
            return Ok(None);
        };
        let c = recover::Constructor::resolve(&self.defs.aliases, family, variant, &arg.span)?;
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
            let field = c.payload.field(i);
            self.error_field(&values[i], field).map_err(|error| {
                error.related(
                    arg.span.clone(),
                    format!(
                        "{family}.{variant} field {} requires {}",
                        i + 1,
                        field.ty().name(&self.defs.aliases)
                    ),
                )
            })
        };
        let first = field(0)?;
        let op = if c.payload.second.is_some() {
            let second = field(1)?;
            Op::PairError([first, second], c)
        } else {
            Op::WrapError(first, c)
        };
        Ok(Some((c.member, op)))
    }

    fn error_field(&mut self, value: &Expr, field: recover::Field) -> Result<LocalId> {
        if let recover::Field::Error(error) = field
            && !matches!(&value.kind, Kind::Name(name) if self.names.contains_key(name))
        {
            let failure = recover::failure(&self.defs.aliases, value, error)?;
            return Ok(self.emit(field.ty(), Op::Failure(failure), &value.span));
        }
        self.expect(value, field.ty())
    }
}
