use super::*;

// Shared receivers cannot move the owning fields. Lookup depends on the
// nominal field set, never on a caller-local allocator parameter index.
impl<'a> Builder<'a> {
    pub(super) fn trait_effects(
        &self,
        callee: &Signature,
        values: &[LocalId],
        needs: &mut Vec<Effect>,
        site: &Span,
    ) -> Result<()> {
        // Repeated variables constrain the declared sets, even if the
        // helper calls no method that uses that particular variable.
        enum Argument<'a> {
            Known(&'a [Effect]),
            Parameter(usize),
        }
        impl Argument<'_> {
            fn agrees(&self, other: &Self) -> bool {
                match (self, other) {
                    (Self::Parameter(a), Self::Parameter(b)) => a == b,
                    (Self::Known(a), Self::Known(b)) => {
                        a.len() == b.len() && a.iter().all(|e| b.contains(e))
                    }
                    _ => false,
                }
            }
        }
        let mut assigned = std::collections::BTreeMap::new();
        let scheme = &callee.receiver_effects;
        for (&position, variables) in &scheme.bindings {
            let value = values[position];
            let Ty::Receiver(bound, record, _) = self.ty(value) else {
                unreachable!()
            };
            let contract = &self.defs.traits[bound];
            let implementation = record.map(|r| contract.selected(r));
            for (slot, &variable) in variables.iter().enumerate() {
                let (arg, origin) = if let Some(implementation) = implementation {
                    if scheme.required.contains(&variable) {
                        crate::restrictions::needs(
                            callee,
                            self.defs,
                            &implementation.effects[slot],
                        )
                        .map_err(|e| {
                            e.related(site.clone(), "receiver passed here")
                                .related(implementation.span.clone(), "effect argument fixed here")
                        })?;
                    }
                    (
                        Argument::Known(implementation.effects[slot].as_slice()),
                        &implementation.span,
                    )
                } else {
                    let index = self.receiver_variable(value, slot, site)?;
                    (Argument::Parameter(index), &self.function.span)
                };
                if let Some((previous, first)) = assigned.insert(variable, (arg, origin))
                    && !previous.agrees(&assigned[&variable].0)
                {
                    return Err(Error::new(
                        site.clone(),
                        "different fixed effect arguments for the same trait parameter",
                    )
                    .related(first.clone(), "first argument fixed here")
                    .related(origin.clone(), "incompatible argument here"));
                }
                if implementation.is_none() && scheme.required.contains(&variable) {
                    self.propagate(value, slot, site)?;
                }
            }
            if let Some(implementation) = implementation {
                scheme.extend(variables, implementation, needs);
            }
        }
        Ok(())
    }

    fn receiver_variable(&self, value: LocalId, slot: usize, site: &Span) -> Result<usize> {
        let index = value.into_raw().into_u32() as usize;
        self.function
            .receiver_effects
            .bindings
            .get(&index)
            .and_then(|variables| variables.get(slot))
            .copied()
            .ok_or_else(|| {
                Error::new(
                    site.clone(),
                    "expected an explicit trait receiver parameter",
                )
            })
    }

    fn propagate(&self, value: LocalId, slot: usize, site: &Span) -> Result<()> {
        let variable = self.receiver_variable(value, slot, site)?;
        if !self.function.receiver_effects.required.contains(&variable) {
            let Ty::Receiver(bound, ..) = self.ty(value) else {
                unreachable!()
            };
            let contract = &self.defs.traits[bound];
            return Err(Error::new(
                site.clone(),
                format!(
                    "propagate the {} effect parameter {} in needs",
                    contract.name, self.function.receiver_effects.variables[variable]
                ),
            )
            .related(self.function.span.clone(), "generic caller declared here"));
        }
        Ok(())
    }

    pub(super) fn trait_argument(
        &mut self,
        bound: usize,
        access: Access,
        arg: &Expr,
    ) -> Result<LocalId> {
        let contract = &self.defs.traits[bound];
        match &arg.kind {
            Kind::Shared(name) | Kind::Borrow(name)
                if matches!(arg.kind, Kind::Borrow(_)) == (access == Access::Exclusive) =>
            {
                let (id, mutable) = self.access(name, &arg.span, access)?;
                let (Ty::Record(record) | Ty::SelfRef(record, _)) = self.ty(id) else {
                    return Err(Error::new(
                        arg.span.clone(),
                        format!("expected a struct implementing {}", contract.name),
                    ));
                };
                if !contract
                    .implementations
                    .iter()
                    .any(|i| i.record.id == record.id)
                {
                    let decl = self.defs.aliases.records.get(record);
                    return Err(Error::new(
                        arg.span.clone(),
                        format!("{} does not implement {}", decl.name, contract.name),
                    )
                    .related(decl.span.clone(), "receiver type declared here"));
                }
                self.trait_receiver(id, mutable, bound, access, &arg.span)
            }
            Kind::Name(name)
                if let (id, _) = self.lookup(name, &arg.span)?
                    && matches!(self.ty(id),Ty::Receiver(t,_,a) if t==bound && a==access) =>
            {
                self.access(name, &arg.span, access)?;
                self.loans.push(Loan {
                    place: Place::whole(self.held.root(id)),
                    access,
                    span: arg.span.clone(),
                });
                Ok(id)
            }
            _ => Err(Error::new(
                arg.span.clone(),
                format!(
                    "borrow the {} receiver with {}",
                    contract.name,
                    if access == Access::Exclusive {
                        "&mut"
                    } else {
                        "&"
                    }
                ),
            )),
        }
    }

    fn trait_receiver(
        &mut self,
        id: LocalId,
        mutable: bool,
        bound: usize,
        access: Access,
        span: &Span,
    ) -> Result<LocalId> {
        let record = self.ty(id).record().unwrap();
        let root = self.held.root(id);
        for i in 0..record.width {
            self.check_field(id, mutable, i, access, span)?;
            if access == Access::Exclusive {
                self.emit(Ty::Unit, Op::ForgetField(root, i), span);
            }
        }
        self.loans.push(Loan {
            place: Place::whole(root),
            access,
            span: span.clone(),
        });
        Ok(self.emit(
            Ty::Receiver(bound, Some(record), access),
            Op::Copy(id),
            span,
        ))
    }

    pub(super) fn trait_slot(
        &self,
        id: LocalId,
        name: &str,
        span: &Span,
    ) -> Result<Option<(usize, usize)>> {
        let bound = match self.ty(id) {
            Ty::Receiver(bound, _, _) => bound,
            Ty::Fields(..) => {
                return Err(Error::new(
                    span.clone(),
                    format!("cannot call {name} through a partial receiver"),
                ));
            }
            Ty::Record(record) | Ty::SelfRef(record, _) => {
                let mut candidates = self.defs.traits.iter().enumerate().filter(|(_, t)| {
                    self.defs.aliases.visibility.trait_visible(&t.name, span)
                        && t.methods.iter().any(|m| m.name == name)
                        && t.implementations.iter().any(|i| i.record.id == record.id)
                });
                let Some((bound, _)) = candidates.next() else {
                    return Err(Error::new(
                        span.clone(),
                        format!(
                            "{} has no method {name}",
                            self.defs.aliases.records.get(record).name
                        ),
                    ));
                };
                if candidates.next().is_some() {
                    return Err(Error::new(
                        span.clone(),
                        format!(
                            "several traits provide {name}, call it in a helper with one explicit trait bound"
                        ),
                    ));
                }
                bound
            }
            _ => return Ok(None),
        };
        let contract = &self.defs.traits[bound];
        let Some(slot) = contract.methods.iter().position(|m| m.name == name) else {
            return Err(Error::new(
                span.clone(),
                format!("{} has no method {name}", contract.name),
            ));
        };
        Ok(Some((bound, slot)))
    }

    pub(super) fn trait_method(
        &mut self,
        receiver: &Expr,
        name: &str,
        args: &[Expr],
        span: &Span,
        route: Route,
    ) -> Result<Option<(&'a Signature, Ty, Op)>> {
        let Kind::Name(local) = &receiver.kind else {
            return Ok(None);
        };
        let Some(&(id, _)) = self.names.get(local) else {
            return Ok(None);
        };
        let Some((bound, slot)) = self.trait_slot(id, name, span)? else {
            return Ok(None);
        };
        let concrete = self.ty(id).record();
        let contract = &self.defs.traits[bound];
        let method = &contract.methods[slot];
        crate::restrictions::require(method, self.function, span)?;
        if method.can_raise() {
            crate::adr_0050_explicit_propagation::check(&self.defs.aliases, method, span, &route)?;
        } else if route != Route::Bare {
            // A marker on an ordinary Result acts on the returned value.
            return Ok(None);
        }
        let access = method.receiver_access;
        let (_, mutable) = self.access(local, &receiver.span, access)?;
        let start = self.loans.len();
        let receiver = if let Ty::Receiver(_, _, actual) = self.ty(id) {
            if actual == Access::Shared && access == Access::Exclusive {
                return Err(Error::new(
                    span.clone(),
                    "mutable trait method requires &mut receiver",
                ));
            }
            self.loans.push(Loan {
                place: Place::whole(self.held.root(id)),
                access,
                span: span.clone(),
            });
            id
        } else {
            self.trait_receiver(id, mutable, bound, access, span)?
        };
        let mut values = self.call_arguments(name, method, None, None, args, span)?;
        self.loans.truncate(start);
        let result_bound = method
            .result_bound
            .as_ref()
            .map(|(bound, _)| bound.bind(&values));
        values.insert(0, receiver);
        let operation = format!("{}.{name}", contract.name);
        let mut promised = std::borrow::Cow::Borrowed(method.needs.as_slice());
        for &slot in &method.receiver_effects.required {
            if let Some(record) = concrete {
                for &e in &contract.selected(record).effects[slot] {
                    if !promised.contains(&e) {
                        promised.to_mut().push(e);
                    }
                }
            } else {
                self.propagate(receiver, slot, span)?;
            }
        }
        // The call graph only contains concrete implementations. A trait
        // can promise fewer restrictions on suspension than its impl.
        if promised.contains(&Effect::Suspend) && !self.function.needs.contains(&Effect::Suspend) {
            return Err(
                Error::new(span.clone(), format!("{operation} requires Suspend"))
                    .related(
                        self.function.span.clone(),
                        format!("{} does not declare Suspend", self.function.name),
                    )
                    .related(method.span.clone(), "this signature allows suspension"),
            );
        }
        let providers = self
            .call_providers(promised.clone(), span, &operation, &route)
            .map_err(|e| e.related(method.span.clone(), "trait method declared here"))?;
        let target = if let Some(record) = concrete {
            let function = contract.selected(record).methods[slot];
            let needs = &self.signatures[function].needs;
            // Each implementation receives just its own handlers in declaration order.
            let providers = if needs.as_slice() == promised.as_ref() {
                providers
            } else {
                self.call_providers(needs.into(), span, &operation, &route)?
            };
            Target::Function(Call {
                function,
                providers,
            })
        } else {
            Target::Abstract(operation)
        };
        let result = if method.can_raise() {
            method.outcome()?
        } else {
            method.result
        };
        Ok(Some((
            method,
            result,
            Op::Call(target, values, result_bound),
        )))
    }
}
