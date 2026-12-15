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
        if errors != c.payload {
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

    pub(super) fn error_constructor(
        &mut self,
        arg: &Expr,
    ) -> Result<Option<(recover::Constructor, LocalId)>> {
        let Kind::Method(receiver, variant, values) = &arg.kind else {
            return Ok(None);
        };
        let Kind::Name(family) = &receiver.kind else {
            return Ok(None);
        };
        let c = recover::Constructor::resolve(&self.defs.aliases, family, variant, &arg.span)?;
        let [payload] = values.as_slice() else {
            return Err(Error::new(arg.span.clone(), "expected one error payload"));
        };
        let ty = Ty::Error(c.payload);
        let source = if let Kind::Name(name) = &payload.kind
            && self.names.contains_key(name)
        {
            self.expect(payload, ty)?
        } else {
            let failure = recover::failure(&self.defs.aliases, payload, c.payload)?;
            self.emit(ty, Op::Failure(failure), &payload.span)
        };
        Ok(Some((c, source)))
    }
}
