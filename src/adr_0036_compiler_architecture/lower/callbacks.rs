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

    pub(super) fn callback_argument(&mut self, formal: &Callback, arg: &Expr) -> Result<Provider> {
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
        if actual.can_raise() {
            return Err(Error::new(
                arg.span.clone(),
                "catch Panic or Raise inside the callback before passing it here",
            )
            .related(actual.span.clone(), "this callback can transfer control"));
        }
        let providers = self.require(&actual.needs, &arg.span, name)?;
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
