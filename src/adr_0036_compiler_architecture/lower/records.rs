use super::*;
use crate::adr_0035_library_policies::Requirement;

impl Builder<'_> {
    pub(super) fn construct(
        &mut self,
        name: &str,
        fields: &[(String, Expr)],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let Some(mut record) = self.defs.aliases.record(name) else {
            return Err(Error::new(span.clone(), format!("unknown struct `{name}`")));
        };
        let decl = self.defs.aliases.records.get(record);
        // Evaluate expressions in source order. The finished value uses
        // declaration order so every caller agrees on the layout.
        let mut values = vec![None; record.width];
        let mut brand = None;
        for (name, value) in fields {
            let index = decl.index(name, &value.span)?;
            if values[index].is_some() {
                return Err(Error::new(
                    value.span.clone(),
                    format!("duplicate field `{name}` in {}", decl.name),
                ));
            }
            let field = &decl.fields[index];
            let input = if let Ty::Buffer(mut storage) = field.ty {
                let id = self.expr(value)?;
                let actual = self.ty(id);
                let Ty::Buffer(got) = actual else {
                    return Err(self.mismatch(&value.span, field.ty, actual));
                };
                storage.brand = *brand.get_or_insert(got.brand);
                if got != storage {
                    return Err(self.mismatch(&value.span, Ty::Buffer(storage), actual));
                }
                id
            } else {
                self.expect(value, field.ty)?
            };
            match &field.requirement {
                Some(Requirement::Bound(contract)) => {
                    let op = Op::CheckLimit(input, contract.bound.bind(&[]));
                    let proof = self.emit(Ty::Unit, op, &value.span);
                    self.body.limit_sites.insert(proof, contract.site.clone());
                }
                Some(Requirement::Predicate(index)) => {
                    self.emit(
                        Ty::Unit,
                        Op::CheckPredicate(input, *index, PredicateSite::Value),
                        &value.span,
                    );
                }
                None => {}
            }
            values[index] = Some(input);
        }
        if let Some(i) = values.iter().position(Option::is_none) {
            return Err(Error::new(
                span.clone(),
                format!("missing field `{}` in {}", decl.fields[i].name, decl.name),
            )
            .related(decl.span.clone(), "struct declared here"));
        }
        record.brand = brand;
        Ok((
            Ty::Record(record),
            Op::Record(values.into_iter().flatten().collect()),
        ))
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
            self.lookup(name, &base.span)?.0
        } else {
            self.expr(base)?
        };
        let (Ty::Record(record) | Ty::SelfRef(record)) = self.ty(id) else {
            return Err(Error::new(
                span.clone(),
                "expected a struct field or an operation call",
            ));
        };
        let decl = self.defs.aliases.records.get(record);
        let index = decl.index(field, span)?;
        if decl.fields[index].ty.holds_buffer() {
            return Err(Error::new(
                span.clone(),
                format!(
                    "field `{field}` owns storage, split the struct with `let {{ {field}, ..rest }} = move ...`"
                ),
            ));
        }
        Ok(self.field_value(id, index, &decl.fields[index], span))
    }

    fn field_value(
        &mut self,
        id: LocalId,
        index: usize,
        field: &crate::adr_0035_library_policies::Field,
        span: &Span,
    ) -> LocalId {
        let ty = match field.ty {
            Ty::Buffer(mut storage) => {
                storage.brand = self.ty(id).record().unwrap().brand.unwrap();
                Ty::Buffer(storage)
            }
            ty => ty,
        };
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
        let input = self.expr(expr)?;
        let Ty::Record(record) = self.ty(input) else {
            return Err(Error::new(
                expr.span.clone(),
                "expected an owned struct to split",
            ));
        };
        let records = &self.defs.aliases.records;
        let decl = records.get(record);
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
            && remainder.brand.is_some()
        {
            return Err(Error::new(
                site.clone(),
                "a wildcard cannot abandon an owned remainder",
            ));
        }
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
        let mut remaining = Vec::new();
        for (i, field) in decl.fields.iter().enumerate() {
            if let Some((name, site)) = fields.iter().find(|(name, _)| name == &field.name) {
                let value = self.field_value(input, i, field, site);
                self.names.insert(name.clone(), (value, false));
            } else {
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
