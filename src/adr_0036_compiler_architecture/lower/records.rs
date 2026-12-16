use super::*;
use crate::adr_0035_library_policies::Requirement;

impl Builder<'_> {
    pub(super) fn construct(
        &mut self,
        name: &str,
        fields: &[(String, Expr)],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let Some(record) = self.defs.aliases.record(name) else {
            return Err(Error::new(span.clone(), format!("unknown struct `{name}`")));
        };
        let decl = &self.defs.aliases.records[record.id];
        // Evaluate expressions in source order. The finished value uses
        // declaration order so every caller agrees on the layout.
        let mut values = vec![None; record.width];
        for (name, value) in fields {
            let index = decl.index(name, &value.span)?;
            if values[index].is_some() {
                return Err(Error::new(
                    value.span.clone(),
                    format!("duplicate field `{name}` in {}", decl.name),
                ));
            }
            let field = &decl.fields[index];
            let input = self.expect(value, field.ty)?;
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
        Ok((
            Ty::Record(record),
            Op::Record(values.into_iter().flatten().collect()),
        ))
    }

    pub(super) fn project(&mut self, base: &Expr, field: &str, span: &Span) -> Result<LocalId> {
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
        let decl = &self.defs.aliases.records[record.id];
        let index = decl.index(field, span)?;
        let field = &decl.fields[index];
        let value = self.emit(field.ty, Op::Field(id, index), span);
        if let Some(Requirement::Bound(contract)) = &field.requirement {
            self.emit(
                Ty::Unit,
                Op::AssumeLimit(value, contract.bound.bind(&[])),
                span,
            );
        }
        Ok(value)
    }
}
