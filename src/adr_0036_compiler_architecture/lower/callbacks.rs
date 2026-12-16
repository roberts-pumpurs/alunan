use super::*;
use crate::adr_0030_generic_scopes as scopes;
use crate::adr_0031_grant_identity::FileScope;

impl<'a> Builder<'a> {
    pub(super) fn callback(&self, name: &str) -> Option<(&'a Callback, Provider)> {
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
        if let Kind::Call(name, args) = &expr.kind
            && let Some((cb, provider)) = self.callback(name)
            && cb.open()
        {
            return self
                .operation(cb.service, 0, provider, name, args, &expr.span)
                .map(Some);
        }
        Ok(self
            .raising_call(expr, Route::Forward)?
            .map(|(_, ty, op)| (ty, op)))
    }

    fn bound_input(&mut self, expr: &Expr, ty: Ty) -> Result<LocalId> {
        let span = &expr.span;
        let scalar = matches!(ResultShape::from_value(ty), Some(ResultShape::Scalar(_)));
        if !scalar && !matches!(ty, Ty::Bytes | Ty::Arguments) {
            return Err(Error::new(
                span.clone(),
                "bind expects a scalar, Bytes or command arguments",
            ));
        }
        let name = match &expr.kind {
            Kind::Constant(..) | Kind::Negative(_) | Kind::Bytes(_) => {
                return self.expect(expr, ty);
            }
            Kind::Name(name) => name,
            _ => {
                return Err(Error::new(
                    span.clone(),
                    "bind expects a literal or an immutable name",
                ));
            }
        };
        let (id, mutable) = self.lookup(name, span)?;
        if mutable {
            return Err(Error::new(span.clone(), "bind needs an immutable input"));
        }
        if self.ty(id) != ty {
            return Err(self.mismatch(span, ty, self.ty(id)));
        }
        // A byte literal has its own immutable slot. Aliases keep that slot.
        // A view into local storage would need a loan through the last call.
        let position = id.into_raw().into_u32() as usize;
        let start = self.function.captures.len();
        if !scalar
            && !(start..start + self.function.params.len()).contains(&position)
            && !self
                .body
                .blocks
                .values()
                .flat_map(|b| &b.instructions)
                .any(|inst| inst.dest == id && matches!(inst.op, Op::Bytes(_)))
        {
            return Err(Error::new(
                span.clone(),
                "bind needs a byte literal or an input view",
            ));
        }
        Ok(id)
    }

    pub(super) fn callback_argument(
        &mut self,
        formal: &Callback,
        arg: &Expr,
        values: &[LocalId],
        caught: bool,
    ) -> Result<Provider> {
        let (name, bound) = match &arg.kind {
            Kind::Name(name) => (name, &[][..]),
            Kind::Call(bind, args)
                if bind == "bind"
                    && args.len() >= 2
                    && let Kind::Name(name) = &args[0].kind =>
            {
                (name, &args[1..])
            }
            _ => {
                return Err(Error::new(
                    arg.span.clone(),
                    "expected a named callback or bind(function, parameter)",
                ));
            }
        };
        let expected = &self.defs.services[formal.service].operations[0];
        let caller_policy = |i: usize| scopes::file(self.ty(values[formal.file_inputs[i]]));
        let caller_brand =
            |&input: &usize| crate::identity::parameter(self.ty(values[input])).unwrap();
        let mismatch = || {
            Error::new(
                arg.span.clone(),
                format!(
                    "callback `{name}` does not match the parameter `{}`",
                    formal.name
                ),
            )
        };
        let contract_mismatch = |actual: &Signature, site: &Span| {
            let error = mismatch();
            if actual.from == expected.from || actual.result != expected.result {
                return error.related(site.clone(), "callback declared here");
            }
            error
                .related(
                    formal.span.clone(),
                    format!(
                        "expected a result borrowing from {}",
                        expected.source_description(&self.defs.aliases)
                    ),
                )
                .related(
                    site.clone(),
                    format!(
                        "this result borrows from {}",
                        actual.source_description(&self.defs.aliases)
                    ),
                )
        };
        if let Some((actual, provider)) = self.callback(name) {
            if !bound.is_empty() {
                return Err(Error::new(
                    arg.span.clone(),
                    "bind requires a named function, not a forwarded callback",
                ));
            }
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
            let forwarded = &self.defs.services[actual.service].operations[0];
            crate::restrictions::require(forwarded, expected, &arg.span)?;
            if (!forwarded.matches_operation(expected) || forwarded.needs != expected.needs)
                || matches!(formal.effects, CallbackEffects::Pure)
                    && !matches!(actual.effects, CallbackEffects::Pure)
            {
                return Err(contract_mismatch(
                    &self.defs.services[actual.service].operations[0],
                    &actual.span,
                ));
            }
            for (i, &source) in actual.file_inputs.iter().enumerate() {
                let got = scopes::file(self.function.params[source].1);
                let want = caller_policy(i);
                if !got.same(want, expected.file_parameters[i].role) {
                    let display = |p: FileScope| p.name(&self.defs.aliases, &self.file_parameters);
                    return Err(Error::new(
                        arg.span.clone(),
                        format!(
                            "file policy mismatch forwarding {name}: expected {}, found {}",
                            display(want),
                            display(got)
                        ),
                    )
                    .related(actual.span.clone(), "forwarded callback declared here")
                    .related(formal.span.clone(), "required callback declared here"));
                }
            }
            for (&source, &target) in actual.brand_inputs.iter().zip(&formal.brand_inputs) {
                let got = crate::identity::parameter(self.function.params[source].1).unwrap();
                let want = caller_brand(&target);
                if got != want {
                    return Err(Error::new(
                        arg.span.clone(),
                        format!(
                            "allocator identity mismatch forwarding {name}: expected {}, found {}",
                            self.brands[want], self.brands[got]
                        ),
                    )
                    .related(actual.span.clone(), "forwarded callback declared here")
                    .related(formal.span.clone(), "required callback declared here"));
                }
            }
            return Ok(provider);
        }
        self.defs.aliases.visibility.check(name, &arg.span)?;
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
        crate::restrictions::require(actual, expected, &arg.span)?;
        if actual.policy.is_some() || !actual.callbacks.is_empty() {
            return Err(contract_mismatch(actual, &actual.span));
        }
        // A bound input is passed before the callback's own arguments.
        let inputs = &actual.params;
        let mut partial;
        let actual = if bound.is_empty() {
            actual
        } else {
            if !actual.from.is_empty()
                || !actual.owners.is_empty()
                || !actual.limits.is_empty()
                || !actual.predicates.is_empty()
                || actual.slices.is_some()
                || actual.result_bound.is_some()
                || !actual.file_parameters.is_empty()
                || !actual.brands.is_empty()
                || bound.len() > actual.params.len()
            {
                return Err(Error::new(
                    arg.span.clone(),
                    "bind requires an unrefined callback with an independent result",
                ));
            }
            partial = actual.clone();
            partial.params.drain(..bound.len());
            &partial
        };
        let expected = scopes::callback(expected, caller_policy);
        let mut policies = vec![None; actual.file_parameters.len()];
        for ((_, ty), (_, expected)) in actual.params.iter().zip(&expected.params) {
            if let (Some(scope), Some(p)) = (ty.file_policy(), expected.file_policy()) {
                for i in scope.slots() {
                    if scope.grant == Some(i) && p.grant.is_none() {
                        return Err(contract_mismatch(actual, &actual.span));
                    }
                    policies[i].get_or_insert(p);
                }
            }
        }
        if policies.contains(&None) {
            return Err(contract_mismatch(actual, &actual.span));
        }
        let resolved = scopes::callback(actual, |i| policies[i].unwrap());
        let actual = resolved.as_ref();
        let bindings = crate::identity::callback_order(actual, &expected)
            .ok_or_else(|| contract_mismatch(actual, &actual.span))?;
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
        let remap = |i| {
            let slot = bindings.iter().position(|&id| id == i).unwrap();
            caller_brand(&formal.brand_inputs[slot])
        };
        let services = actual
            .needs
            .iter()
            .copied()
            .filter(|e| e.raised().is_none())
            .map(|effect| crate::identity::effect(effect, remap))
            .collect::<Vec<_>>();
        let providers = self.require(&services, &arg.span, name)?;
        if caught {
            self.check_providers(&providers, &arg.span)?;
        }
        let captures = bound
            .iter()
            .zip(inputs)
            .map(|(expr, (_, ty))| self.bound_input(expr, *ty))
            .collect::<Result<_>>()?;
        let slot = self.body.installations.len();
        if actual
            .params
            .iter()
            .any(|(_, ty)| matches!(ty, Ty::AppendDir(_)))
        {
            self.directory_callbacks
                .push((slot, actual.params.iter().map(|(_, ty)| *ty).collect()));
        }
        self.body.installations.push(Installation {
            service: formal.service,
            captures,
            methods: vec![Call {
                function,
                providers,
            }],
            span: arg.span.clone(),
        });
        Ok(Provider::Local(slot))
    }
}
