use super::*;

impl Builder<'_> {
    pub(super) fn return_slices(&mut self, expr: &Expr) -> Result<LocalId> {
        let Kind::Pair(left, right) = &expr.kind else {
            return Err(Error::new(
                expr.span.clone(),
                "return a pair of mutable byte ranges",
            ));
        };
        let contract = self.function.slices.as_ref().unwrap();
        let params = self
            .function
            .params
            .iter()
            .map(|(name, _)| self.names[name].0)
            .collect::<Vec<_>>();
        let mut part = |value: &Expr, index: usize| {
            if !matches!(value.kind, Kind::Range(..)) {
                return Err(Error::new(
                    value.span.clone(),
                    "return a range such as `&mut data[0..mid]`",
                ));
            }
            let id = self.argument(value, Ty::ByteArray)?;
            if let Some(p) = &contract.0[index] {
                let proof = self.emit(
                    Ty::Unit,
                    Op::CheckLimit(id, p.bound.bind(&params)),
                    &value.span,
                );
                self.body.limit_sites.insert(proof, p.site.clone());
            }
            Ok(id)
        };
        let parts = [part(left, 0)?, part(right, 1)?];
        Ok(self.emit(Ty::SlicePair, Op::SlicePair(parts), &expr.span))
    }

    pub(super) fn unpack_slices(
        &mut self,
        names: &[String; 2],
        expr: &Expr,
        span: &Span,
    ) -> Result<()> {
        let Kind::Call(name, args) = &expr.kind else {
            return Err(Error::new(
                expr.span.clone(),
                "expected a call returning two mutable byte slices",
            ));
        };
        let index = self
            .target(name, &expr.span)
            .filter(|_| self.callback(name).is_none())
            .ok_or_else(|| {
                Error::new(
                    expr.span.clone(),
                    "expected a named function returning two mutable slices",
                )
            })?;
        let callee = &self.signatures[index];
        let Some(contract) = &callee.slices else {
            return Err(Error::new(
                expr.span.clone(),
                format!("{name} does not return two mutable slices"),
            ));
        };
        let (ty, op) = self.function_call(index, args, &expr.span, Route::Bare)?;
        let Op::Call(_, values, _) = &op else {
            unreachable!()
        };
        let source = values[callee.from[0]];
        let bounds = contract.bounds().map(|bound| bound.map(|b| b.bind(values)));
        let pair = self.emit(ty, op, &expr.span);
        for (i, (name, bound)) in names.iter().zip(bounds).enumerate() {
            super::super::resolve::binding(self.defs, name, span)?;
            if self.names.contains_key(name) || self.callback(name).is_some() {
                return Err(Error::new(
                    span.clone(),
                    format!("duplicate binding `{name}`"),
                ));
            }
            let view = self.emit(Ty::ByteArray, Op::Part(pair, i), span);
            self.body.slice_parents.insert(view, source);
            if let Some(bound) = bound {
                self.emit(Ty::Unit, Op::AssumeLimit(view, bound), span);
            }
            self.names.insert(name.clone(), (view, true));
        }
        Ok(())
    }
}
