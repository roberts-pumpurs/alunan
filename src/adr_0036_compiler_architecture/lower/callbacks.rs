use super::*;

impl Builder<'_> {
    pub(super) fn callback(&self, name: &str) -> Option<(&Callback, Provider)> {
        let first = self
            .function
            .needs
            .iter()
            .filter(|e| matches!(e, Effect::User(_)))
            .count();
        self.function
            .callbacks
            .iter()
            .enumerate()
            .find(|(_, cb)| cb.name == name)
            .map(|(i, cb)| (cb, Provider::Parameter(first + i)))
    }

    pub(super) fn forwarded_effect(&self, callee: &Signature, args: &[Expr]) -> Option<&str> {
        callee
            .callbacks
            .iter()
            .filter(|cb| cb.open())
            .find_map(|formal| {
                let Some(Expr {
                    kind: Kind::Name(name),
                    ..
                }) = args.get(formal.position)
                else {
                    return None;
                };
                let (actual, _) = self.callback(name)?;
                match &actual.effects {
                    CallbackEffects::Open(var) => Some(var.as_str()),
                    _ => None,
                }
            })
    }

    // An open callback needs a marker even when the chosen implementation
    // returns normally. In that case the marker emits only an ordinary call.
    pub(super) fn marked_call(&mut self, expr: &Expr) -> Result<Option<(Ty, Op)>> {
        if let Some((id, slot, args)) = self.raising_operation(expr)? {
            return self
                .service_request(id, slot, args, &expr.span, Route::Forward)
                .map(Some);
        }
        let Kind::Call(name, args) = &expr.kind else {
            return Ok(None);
        };
        if let Some((cb, provider)) = self.callback(name) {
            if cb.open() {
                return self
                    .operation(cb.service, 0, provider, name, args, &expr.span)
                    .map(Some);
            }
        } else if let Some(function) = self.target(name, &expr.span) {
            let callee = &self.signatures[function];
            if callee.can_raise() || self.forwarded_effect(callee, args).is_some() {
                return self
                    .function_call(function, args, &expr.span, Route::Forward)
                    .map(Some);
            }
        }
        Ok(None)
    }

    pub(super) fn callback_argument(
        &mut self,
        formal: &Callback,
        arg: &Expr,
        caught: bool,
    ) -> Result<Provider> {
        let Kind::Name(name) = &arg.kind else {
            return Err(Error::new(arg.span.clone(), "expected a named callback"));
        };
        let mismatch = || {
            Error::new(
                arg.span.clone(),
                format!(
                    "callback `{name}` does not match the parameter `{}`",
                    formal.name
                ),
            )
        };
        if let Some((actual, provider)) = self.callback(name) {
            if caught && !matches!(actual.effects, CallbackEffects::Pure) {
                return Err(Error::new(
                    arg.span.clone(),
                    "cannot prove an open callback is read-only",
                ));
            }
            if let CallbackEffects::NoRaise(bound) = &formal.effects
                && let CallbackEffects::Open(var) = &actual.effects
            {
                return Err(Error::new(
                    arg.span.clone(),
                    format!("forwarding `{name}` requires `{var}: NoRaise`"),
                )
                .related(bound.clone(), "callback must exclude Panic and Raise"));
            }
            if actual.service != formal.service
                || matches!(formal.effects, CallbackEffects::Pure)
                    && !matches!(actual.effects, CallbackEffects::Pure)
            {
                return Err(mismatch());
            }
            return Ok(provider);
        }
        let (function, actual) = self
            .signatures
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == *name && !self.names.contains_key(name))
            .ok_or_else(|| {
                Error::new(
                    arg.span.clone(),
                    format!("expected a function, found `{name}`"),
                )
            })?;
        let expected = &self.defs.services[formal.service].operations[0];
        if !actual.brands.is_empty()
            || !actual.callbacks.is_empty()
            || !actual.matches_operation(expected)
        {
            return Err(mismatch().related(actual.span.clone(), "function declared here"));
        }
        if matches!(formal.effects, CallbackEffects::Pure) && !actual.needs.is_empty() {
            return Err(Error::new(
                arg.span.clone(),
                format!("{} requires an effect-free callback", formal.name),
            )
            .related(actual.span.clone(), "effects declared here"));
        }
        if let CallbackEffects::NoRaise(bound) = &formal.effects
            && let Some(effect) = actual.escaping().next()
        {
            let effect = crate::resources::describe(self.defs, actual, effect);
            return Err(Error::new(
                arg.span.clone(),
                format!("callback `{name}` declares {effect}, which violates NoRaise"),
            )
            .related(bound.clone(), "callback must exclude Panic and Raise")
            .related(
                actual.span.clone(),
                "handle this effect inside the callback",
            ));
        }
        if caught {
            crate::adr_0048_panic_recovery::check_catch(actual, &arg.span)?;
        }
        if !actual.escaping().eq(expected.escaping()) {
            return Err(mismatch().related(actual.span.clone(), "callback control effects differ"));
        }
        // The helper signature already includes the callback's escaping
        // effects. All ordinary permissions remain bound at this site.
        let services = actual
            .needs
            .iter()
            .copied()
            .filter(|e| e.raised().is_none())
            .collect::<Vec<_>>();
        let providers = self.require(&services, &arg.span, name)?;
        if caught {
            self.check_providers(&providers, &arg.span)?;
        }
        let slot = self.body.installations.len();
        self.body.installations.push(Installation {
            service: formal.service,
            captures: vec![],
            methods: vec![Call {
                function,
                providers,
            }],
            span: arg.span.clone(),
        });
        Ok(Provider::Local(slot))
    }
}
