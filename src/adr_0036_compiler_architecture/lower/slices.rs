use super::*;

impl Builder<'_> {
    pub(super) fn return_slices(&mut self, expr: &Expr) -> Result<LocalId> {
        if let Some(pair) = self.slice_call(expr, &expr.span, None)? {
            return Ok(pair);
        }
        let Kind::Pair(left, right) = &expr.kind else {
            return Err(Error::new(
                expr.span.clone(),
                "return a pair of mutable byte ranges",
            ));
        };
        let mut part = |value: &Expr, index: usize| {
            if !matches!(value.kind, Kind::Range(..) | Kind::Name(_)) {
                return Err(Error::new(
                    value.span.clone(),
                    "return a range such as `&mut data[0..mid]` or a named mutable slice",
                ));
            }
            // Both views become exclusive together at Pair. Check their
            // regions there so empty reborrows work in either order.
            let start = self.loans.len();
            let id = self.argument(value, Ty::ByteArray)?;
            self.loans.truncate(start);
            self.check_return_length(id, index, &value.span);
            Ok(id)
        };
        let parts = [part(left, 0)?, part(right, 1)?];
        if parts[0] == parts[1] {
            return Err(Error::new(
                right.span.clone(),
                "cannot return the same mutable slice twice",
            )
            .related(left.span.clone(), "first returned here"));
        }
        Ok(self.emit(Ty::SlicePair, Op::Pair(parts), &expr.span))
    }

    fn check_return_length(&mut self, id: LocalId, index: usize, span: &Span) {
        let Some(p) = &self.function.slices.as_ref().unwrap().0[index] else {
            return;
        };
        let params = self
            .function
            .params
            .iter()
            .map(|(name, _)| self.names[name].0)
            .collect::<Vec<_>>();
        let proof = self.emit(Ty::Unit, Op::CheckLimit(id, p.bound.bind(&params)), span);
        self.body.limit_sites.insert(proof, p.site.clone());
    }

    // Destructuring needs the named parts. When forwarding the pair
    // directly, prove each promised length without extracting a slice.
    fn slice_call(
        &mut self,
        expr: &Expr,
        span: &Span,
        names: Option<&[crate::syntax::BoundName; 2]>,
    ) -> Result<Option<LocalId>> {
        if let Kind::Call(name, args) = &expr.kind
            && self.callback(name).is_none()
            && let Some(index) = self.target(name, &expr.span)
            && let Some(contract) = &self.signatures[index].slices
        {
            let (ty, op) = self.function_call(index, None, args, &expr.span, Route::Bare)?;
            let Op::Call(_, values, _) = &op else {
                unreachable!()
            };
            let source = values[self.signatures[index].from[0].param];
            let bounds = contract.bounds().map(|bound| bound.map(|b| b.bind(values)));
            let pair = self.emit(ty, op, &expr.span);
            for (i, bound) in bounds.into_iter().enumerate() {
                let view = if let Some(names) = names {
                    if names[i].0 == "_" {
                        continue;
                    }
                    let view = self.emit(Ty::ByteArray, Op::Part(pair, i), span);
                    self.body.slice_parents.insert(view, source);
                    self.names.insert(names[i].0.clone(), (view, true));
                    view
                } else if self.function.slices.as_ref().unwrap().0[i].is_some() {
                    self.emit(Ty::Usize, Op::BoundLength, span)
                } else {
                    continue;
                };
                if let Some(bound) = bound {
                    self.emit(Ty::Unit, Op::AssumeLimit(view, bound), span);
                }
                if names.is_none() {
                    self.check_return_length(view, i, span);
                }
            }
            return Ok(Some(pair));
        }
        Ok(None)
    }

    pub(super) fn check_pair_names(
        &self,
        names: &[crate::syntax::BoundName; 2],
        span: &Span,
    ) -> Result<()> {
        for (name, _) in names {
            if name == "_" {
                continue;
            }
            self.binding(name, span)?;
            if self.names.contains_key(name)
                || self.callback(name).is_some()
                || names[0].0 == names[1].0
            {
                return Err(Error::new(
                    span.clone(),
                    format!("duplicate binding `{name}`"),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn split_storage_pair(
        &mut self,
        pair: LocalId,
        names: &[crate::syntax::BoundName; 2],
        borrow: Option<(Access, bool)>,
        span: &Span,
    ) -> Result<()> {
        let decl = self
            .defs
            .aliases
            .records
            .get(self.ty(pair).record().unwrap());
        for (i, (name, _)) in names.iter().enumerate() {
            if name == "_" {
                if borrow.is_none() {
                    return Err(Error::new(
                        span.clone(),
                        "cannot discard an owner in a pair, bind and release or transfer each owner",
                    ));
                }
                continue;
            }
            let value = match borrow {
                Some((access, mutable)) => self.borrow_field(pair, mutable, i, access, span)?,
                None => self.field_value(pair, i, &decl.fields[i], span),
            };
            self.names.insert(name.clone(), (value, false));
        }
        Ok(())
    }

    pub(super) fn unpack_pair(
        &mut self,
        names: &[crate::syntax::BoundName; 2],
        expr: &Expr,
        span: &Span,
    ) -> Result<()> {
        self.check_pair_names(names, span)?;
        if let Kind::Shared(name) | Kind::Borrow(name) = &expr.kind {
            let (pair, mutable) = self.binding_info(name, &expr.span)?;
            let storage = self
                .ty(pair)
                .record()
                .is_some_and(|r| self.defs.aliases.records.get(r).positional);
            if !storage && !matches!(self.ty(pair), Ty::ResultPair(_)) {
                return Err(Error::new(
                    expr.span.clone(),
                    "expected a pair of owners or results to borrow",
                ));
            }
            let access = if matches!(expr.kind, Kind::Borrow(_)) {
                // Storage projections check each field's write permission.
                if !storage && !mutable {
                    return Err(Error::new(
                        expr.span.clone(),
                        format!("declare `{name}` with let mut to borrow it exclusively"),
                    ));
                }
                Access::Exclusive
            } else {
                Access::Shared
            };
            if names.iter().all(|(n, _)| n == "_") {
                return Err(Error::new(
                    span.clone(),
                    "name at least one element to borrow",
                ));
            }
            if storage {
                return self.split_storage_pair(pair, names, Some((access, mutable)), span);
            }
            for (i, (binding, _)) in names.iter().enumerate() {
                if binding == "_" {
                    continue;
                }
                let place = Place::field(pair, i);
                crate::ownership::check(&self.loans, place, access, name, &expr.span)?;
                let alias = self.hold(pair, Ty::ResultRef, place, access, &expr.span);
                self.names.insert(binding.clone(), (alias, false));
            }
            return Ok(());
        }
        if self.slice_call(expr, span, Some(names))?.is_some() {
            return Ok(());
        }
        let pair = self.expr(expr)?;
        if let Ty::Record(record) = self.ty(pair)
            && self.defs.aliases.records.get(record).positional
        {
            return self.split_storage_pair(pair, names, None, span);
        }
        if let Ty::RecoveryPair(record, errors) = self.ty(pair) {
            let [(owner, _), (reason, _)] = names;
            if owner == "_" {
                return Err(Error::new(
                    span.clone(),
                    "cannot discard the cleanup owner, bind and release or transfer it",
                ));
            }
            if reason != "_" {
                let error = self.emit(Ty::Error(errors), Op::UnwrapError(pair, 1), span);
                self.names.insert(reason.clone(), (error, false));
            }
            let handle = self.emit(Ty::Record(record), Op::UnwrapError(pair, 0), span);
            self.names.insert(owner.clone(), (handle, false));
            return Ok(());
        }
        let Ty::ResultPair(parts) = self.ty(pair) else {
            return Err(Error::new(
                expr.span.clone(),
                "expected a pair of owners, results or mutable slices",
            ));
        };
        for (i, ((name, _), ty)) in names.iter().zip(parts.types()).enumerate() {
            if name == "_" {
                continue;
            }
            let value = self.emit(ty, Op::Part(pair, i), span);
            self.names.insert(name.clone(), (value, false));
        }
        Ok(())
    }
}
