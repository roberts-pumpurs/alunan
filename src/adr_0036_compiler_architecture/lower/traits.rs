use super::*;

// Shared receivers cannot move the owning fields. Lookup depends on the
// nominal field set, never on a caller-local allocator parameter index.
impl Builder<'_> {
    pub(super) fn trait_argument(&mut self, bound: usize, arg: &Expr) -> Result<LocalId> {
        let contract = &self.defs.traits[bound];
        match &arg.kind {
            Kind::Shared(name) => {
                let (id, _) = self.lookup(name, &arg.span)?;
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
                self.loans.push(Loan {
                    place: Place::whole(self.held.root(id)),
                    access: Access::Shared,
                    span: arg.span.clone(),
                });
                Ok(self.emit(Ty::Receiver(bound, Some(record)), Op::Copy(id), &arg.span))
            }
            Kind::Name(name)
                if let (id, _) = self.lookup(name, &arg.span)?
                    && matches!(self.ty(id),Ty::Receiver(t,_) if t==bound) =>
            {
                Ok(id)
            }
            _ => Err(Error::new(
                arg.span.clone(),
                format!("borrow the {} receiver with &", contract.name),
            )),
        }
    }

    pub(super) fn trait_method(
        &mut self,
        receiver: LocalId,
        name: &str,
        args: &[Expr],
        span: &Span,
    ) -> Result<(Ty, Op)> {
        let start = self.loans.len();
        let receiver = match self.ty(receiver) {
            Ty::Receiver(..) => receiver,
            Ty::Fields(..) => {
                return Err(Error::new(
                    span.clone(),
                    format!("cannot call {name} through a partial receiver"),
                ));
            }
            Ty::Record(record) | Ty::SelfRef(record, _) => {
                let mut candidates = self.defs.traits.iter().enumerate().filter(|(_, t)| {
                    t.methods.iter().any(|m| m.name == name)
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
                self.loans.push(Loan {
                    place: Place::whole(self.held.root(receiver)),
                    access: Access::Shared,
                    span: span.clone(),
                });
                self.emit(Ty::Receiver(bound, Some(record)), Op::Copy(receiver), span)
            }
            _ => unreachable!(),
        };
        let Ty::Receiver(bound, concrete) = self.ty(receiver) else {
            unreachable!()
        };
        let contract = &self.defs.traits[bound];
        let Some((slot, method)) = contract
            .methods
            .iter()
            .enumerate()
            .find(|(_, m)| m.name == name)
        else {
            return Err(Error::new(
                span.clone(),
                format!("{} has no method {name}", contract.name),
            ));
        };
        let mut values = self.arguments(name, method, args, span)?;
        self.loans.truncate(start);
        values.insert(0, receiver);
        let operation = format!("{}.{name}", contract.name);
        // The call graph only contains concrete implementations. A trait
        // can promise fewer restrictions on suspension than its impl.
        if method.needs.contains(&Effect::Suspend)
            && !self.function.needs.contains(&Effect::Suspend)
        {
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
            .require(&method.needs, span, &operation)
            .map_err(|e| e.related(method.span.clone(), "trait method declared here"))?;
        let target = if let Some(record) = concrete {
            let implementation = contract
                .implementations
                .iter()
                .find(|i| i.record.id == record.id)
                .unwrap();
            let function = implementation.methods[slot];
            let needs = &self.signatures[function].needs;
            // Each implementation receives just its own handlers in declaration order.
            let providers = if *needs == method.needs {
                providers
            } else {
                self.require(needs, span, &operation)?
            };
            Target::Function(Call {
                function,
                providers,
            })
        } else {
            Target::Abstract(operation)
        };
        Ok((method.result, Op::Call(target, values, None)))
    }
}
