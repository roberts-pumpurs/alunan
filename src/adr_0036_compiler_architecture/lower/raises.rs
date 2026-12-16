use super::*;

impl Builder<'_> {
    pub(super) fn target(&self, name: &str, span: &Span) -> Option<usize> {
        self.instance
            .targets
            .get(span)
            .copied()
            .or_else(|| self.signatures.iter().position(|s| s.name == name))
    }

    // A catch or marker covers just the named call. Arguments are still
    // evaluated in the caller and must account for their own effects.
    pub(super) fn raising_call(
        &mut self,
        expr: &Expr,
        route: Route,
    ) -> Result<Option<(usize, Ty, Op)>> {
        let (function, receiver, args) = match &expr.kind {
            Kind::Call(name, args) | Kind::PolicyCall(name, _, args)
                if self.callback(name).is_none() =>
            {
                let Some(function) = self.target(name, &expr.span) else {
                    return Ok(None);
                };
                (function, None, args)
            }
            Kind::Method(receiver, name, args) => {
                let Some((function, receiver)) = self.inherent_method(receiver, name)? else {
                    return Ok(None);
                };
                (function, receiver, args)
            }
            _ => return Ok(None),
        };
        let callee = &self.signatures[function];
        if !callee.can_raise()
            && (route != Route::Forward || self.forwarded_effect(callee, args).is_none())
        {
            return Ok(None);
        }
        let (ty, op) = self.function_call(function, receiver.as_ref(), args, &expr.span, route)?;
        Ok(Some((function, ty, op)))
    }

    pub(super) fn raising_operation<'e>(
        &self,
        expr: &'e Expr,
    ) -> Result<Option<(usize, usize, &'e [Expr])>> {
        let Kind::Method(receiver, member, args) = &expr.kind else {
            return Ok(None);
        };
        let Some(Effect::User(id)) = self.request_effect(receiver)? else {
            return Ok(None);
        };
        Ok(self.defs.services[id]
            .operations
            .iter()
            .position(|op| op.name == *member && op.can_raise())
            .map(|slot| (id, slot, args.as_slice())))
    }

    // Follow the providers fixed at installation. A parameter supplied by
    // an unknown caller could mutate state even if the operation cannot.
    pub(super) fn check_providers(&self, providers: &[Provider], site: &Span) -> Result<()> {
        let mut pending = providers.to_vec();
        let mut seen = std::collections::BTreeSet::new();
        while let Some(p) = pending.pop() {
            let Provider::Local(index) = p else {
                return Err(Error::new(
                    site.clone(),
                    "catch requires a read-only validator, install a known handler around the catch",
                ));
            };
            if !seen.insert(index) {
                continue;
            }
            let installation = &self.body.installations[index];
            for method in &installation.methods {
                crate::adr_0048_panic_recovery::check_catch(
                    &self.signatures[method.function],
                    site,
                )
                .map_err(|e| e.related(installation.span.clone(), "handler installed here"))?;
                pending.extend(&method.providers);
            }
        }
        Ok(())
    }

    pub(super) fn normal_return(&mut self, mut value: LocalId, site: &Span) -> Result<()> {
        if self.function.can_raise() {
            // A returned Err from ? can have a different success layout.
            if self.ty(value) != self.function.result {
                value = self.emit(self.function.result, Op::Copy(value), site);
            }
            let outcome = self.function.outcome()?;
            value = self.emit(outcome, Op::Ok(value), site);
        }
        self.exit(Exit::Return(Some(value)), site);
        Ok(())
    }

    pub(super) fn escape(&mut self, error: LocalId, site: &Span) {
        // An attempt handles returned errors only. A raise leaves every
        // active scope in this frame, including the attempt.
        self.cleanup(0, true);
        self.exit(Exit::Return(Some(error)), site);
    }
}

impl Builder<'_> {
    pub(super) fn raise(&mut self, args: &[Expr], site: &Span) -> Result<LocalId> {
        let [arg] = args else {
            return Err(Error::new(site.clone(), "Raise.raise expects one error"));
        };
        let (member, error) = if let Kind::Name(name) | Kind::Move(name) | Kind::Copy(name) =
            &arg.kind
            && self.names.contains_key(name)
        {
            let id = self.expr(arg)?;
            let Ty::Error(member) = self.ty(id) else {
                return Err(Error::new(arg.span.clone(), "expected an error value"));
            };
            (member, id)
        } else if let Some((member, op)) = self.error_constructor(arg, None)? {
            (member, self.emit(Ty::Error(member), op, &arg.span))
        } else {
            let family = match &arg.kind {
                Kind::Member(receiver, _) => match &receiver.kind {
                    Kind::Name(name) => Some(name),
                    _ => None,
                },
                Kind::Name(name) | Kind::Call(name, _) => Some(name),
                _ => None,
            };
            let member = family
                .and_then(|name| self.defs.aliases.errors(name))
                .filter(|member| member.single())
                .ok_or_else(|| {
                    Error::new(arg.span.clone(), "expected a named error or enum variant")
                })?;
            let failure = recover::failure(&self.defs.aliases, arg, member)?;
            (
                member,
                self.emit(Ty::Error(member), Op::Failure(failure), &arg.span),
            )
        };
        self.require(&[Effect::Raise(member)], site, "Raise.raise")?;
        let error = if member == Errors::PANIC {
            self.emit(
                Ty::Error(member),
                Op::SetInfoExit(error, InfoExit::Raise),
                site,
            )
        } else {
            error
        };
        self.escape(error, site);
        Ok(self.local(Ty::Never))
    }

    pub(super) fn catch(&mut self, expr: &Expr) -> Result<LocalId> {
        let mut inner = expr;
        let mut catches = vec![];
        while let Kind::Catch(next, ty) = &inner.kind {
            let effect = match ty {
                None => Effect::Panic,
                Some(t) => crate::adr_0049_typed_raise::effect(&self.defs.aliases, t)?,
            };
            catches.push(effect);
            inner = next;
        }
        let (callee, ty, op) =
            if let Some((function, ty, op)) = self.raising_call(inner, Route::Catch)? {
                (&self.signatures[function], ty, op)
            } else if let Some((id, slot, args)) = self.raising_operation(inner)? {
                let (ty, op) = self.service_request(id, slot, args, &inner.span, Route::Catch)?;
                (&self.defs.services[id].operations[slot], ty, op)
            } else {
                return Err(Error::new(
                    inner.span.clone(),
                    "expected a direct call that declares Panic or Raise",
                ));
            };
        for effect in callee.escaping() {
            if !catches.contains(&effect) {
                let name = effect.catch_name(&self.defs.aliases);
                return Err(Error::new(
                    inner.span.clone(),
                    format!("{} requires {name} here", callee.name),
                )
                .related(callee.span.clone(), "this effect can escape the call"));
            }
        }
        let raw = self.emit(ty, op, &inner.span);
        if catches.len() == 1 {
            return Ok(raw);
        }
        let ([outer, nearest], Some(members)) = (
            catches.as_slice(),
            ResultShape::from_value(callee.result).and_then(crate::unions::Scalars::from_shape),
        ) else {
            return Err(Error::new(
                expr.span.clone(),
                "at most two Result layers are supported",
            ));
        };
        let outside = outer.raised().unwrap();
        let inside = nearest.raised().unwrap();
        let wrapped = Ty::Result(ResultShape::Nested(members, inside), outside);
        // No branch when the outer catch cannot receive any error.
        if outer == nearest || !callee.needs.contains(outer) {
            return Ok(self.emit(wrapped, Op::Ok(raw), &expr.span));
        }
        let dest = self.local(wrapped);
        let yes = self.new_block(&expr.span);
        let no = self.new_block(&expr.span);
        let join = self.new_block(&expr.span);
        let test = if outside == inside && callee.needs.contains(nearest) {
            let exit = if *outer == Effect::Panic {
                InfoExit::Panic
            } else {
                InfoExit::Raise
            };
            Op::IsInfoExit(raw, exit)
        } else {
            Op::IsCase(raw, crate::patterns::Case::Err(outside))
        };
        let test = self.emit(Ty::Bool, test, &expr.span);
        self.exit(Exit::Branch { test, yes, no }, &expr.span);
        self.current = yes;
        self.assign(dest, Op::Copy(raw), &expr.span);
        self.exit(Exit::Jump(join), &expr.span);
        self.current = no;
        self.assign(dest, Op::Ok(raw), &expr.span);
        self.exit(Exit::Jump(join), &expr.span);
        self.current = join;
        Ok(dest)
    }
}
