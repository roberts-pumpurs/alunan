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

    pub(super) fn open(&self, callback: &Callback) -> bool {
        callback.variable.is_some()
            && !matches!(
                self.defs.services[callback.service].operations[0].result,
                Ty::Result(..)
            )
    }

    pub(super) fn forwards_callback(&self, callee: &Signature, args: &[Expr]) -> bool {
        callee.callbacks.iter().any(|formal| {
            let Some(Expr {
                kind: Kind::Name(name),
                ..
            }) = args.get(formal.position)
            else {
                return false;
            };
            self.open(formal)
                && self
                    .callback(name)
                    .is_some_and(|(actual, _)| self.open(actual))
        })
    }

    // An open callback needs a marker even when the chosen implementation
    // returns normally. In that case the marker emits only an ordinary call.
    pub(super) fn marked_call(&mut self, expr: &Expr) -> Result<Option<(Ty, Op)>> {
        let Kind::Call(name, args) = &expr.kind else {
            return Ok(None);
        };
        if let Some((cb, provider)) = self.callback(name) {
            if self.open(cb) {
                return self
                    .operation(cb.service, 0, provider, name, args, &expr.span)
                    .map(Some);
            }
        } else if let Some(function) = self.target(name, &expr.span) {
            let callee = &self.signatures[function];
            if callee.can_raise()
                || self.forwards_callback(callee, args) && !matches!(callee.result, Ty::Result(..))
            {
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
            if caught && actual.variable.is_some() {
                return Err(Error::new(
                    arg.span.clone(),
                    "cannot prove an open callback is read-only",
                ));
            }
            if actual.service != formal.service
                || formal.variable.is_none() && actual.variable.is_some()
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
        if formal.variable.is_none() && !actual.needs.is_empty() {
            return Err(Error::new(
                arg.span.clone(),
                format!("{} requires an effect-free callback", formal.name),
            )
            .related(actual.span.clone(), "effects declared here"));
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
