use super::super::resolve::{Scope, callbacks as resolve_callback, scoped_signature};
use super::*;
use crate::{
    aliases::generics::{GenericFunction, Input, Pattern, specialized_name},
    syntax::TypeName,
};

#[derive(Clone)]
pub(crate) struct Specialization {
    pub name: String,
    pub types: Vec<Ty>,
    ancestors: Vec<String>,
}

fn slice(ty: Ty, span: &Span) -> Result<Ty> {
    match ty {
        Ty::Record(r) => Ok(Ty::RecordSlice(r)),
        Ty::Parameter(ParameterType::Copy(i)) => Ok(Ty::Parameter(ParameterType::Slice(i))),
        _ => Err(Error::new(
            span.clone(),
            "expected a slice of a Copy struct",
        )),
    }
}

impl Specialization {
    pub(in super::super) fn abstract_body(
        defs: &Definitions,
        template: &GenericFunction,
        services: &mut Vec<Service>,
    ) -> Result<(Self, Signature)> {
        let instance = Self {
            name: template.header.name.clone(),
            types: template.abstract_types.clone(),
            ancestors: vec![],
        };
        let signature = instance.signature(defs, services)?;
        Ok((instance, signature))
    }

    fn signature(&self, defs: &Definitions, services: &mut Vec<Service>) -> Result<Signature> {
        let template = &defs.generic_functions[&self.name];
        let mut header = template.header.clone();
        header.name = specialized_name(&defs.aliases, &self.name, &self.types);
        let bindings = self.types.iter().copied().map(Some).collect::<Vec<_>>();
        let apply = |p: &Pattern| Ok(p.substitute(&defs.aliases, &bindings)?.unwrap());
        let mut inputs = Vec::new();
        let mut callbacks = Vec::new();
        for (position, input) in template.inputs.iter().enumerate() {
            match input {
                Input::Value(p) => inputs.push(apply(p)?),
                Input::Slice(i) => inputs.push(slice(self.types[*i], &header.span)?),
                Input::Callback {
                    name,
                    operation,
                    params,
                    result,
                } => {
                    resolve_callback::callback_binding(defs, name, &operation.span)?;
                    let types = params.iter().map(apply).collect::<Result<Vec<_>>>()?;
                    let op = scoped_signature(
                        defs,
                        operation.as_ref().clone(),
                        &[],
                        Scope::Specialization(&types, apply(result)?),
                    )?;
                    callbacks.push(Callback {
                        name: name.clone(),
                        span: operation.span.clone(),
                        position,
                        service: resolve_callback::service(&defs.services, services, op),
                        effects: CallbackEffects::Pure,
                        brand_inputs: vec![],
                        file_inputs: vec![],
                    });
                }
            }
        }
        let mut signature = scoped_signature(
            defs,
            header,
            &[],
            Scope::Specialization(&inputs, apply(&template.output)?),
        )?;
        signature.callbacks = callbacks;
        if signature.can_raise() {
            return Err(Error::new(
                signature.span,
                "ordinary generic helpers cannot raise",
            ));
        }
        Ok(signature)
    }
}

impl Builder<'_> {
    pub(super) fn annotation(&self, t: &TypeName) -> Result<Ty> {
        if let Some(instance) = &self.instance.generic {
            let aliases = &self.defs.aliases;
            let template = &self.defs.generic_functions[&instance.name];
            if crate::aliases::generics::uses_parameter(t, &template.parameters, &|name| {
                aliases.generic_records.contains_key(name)
            }) {
                let pattern = Pattern::resolve(aliases, &template.parameters, t)?;
                let args = instance.types.iter().copied().map(Some).collect::<Vec<_>>();
                return Ok(pattern.substitute(aliases, &args)?.unwrap());
            }
        }
        crate::adr_0029_scoped_io::append::value_type(
            self.defs,
            t,
            &self.brands,
            &self.file_parameters,
        )
    }

    pub(super) fn generic_call(
        &mut self,
        template: &GenericFunction,
        args: &[Expr],
        span: &Span,
        expected: Option<Ty>,
    ) -> Result<(Ty, Op)> {
        let aliases = &self.defs.aliases;
        let name = &template.header.name;
        aliases.visibility.check(name, span)?;
        if args.len() != template.inputs.len() {
            return Err(Error::new(
                span.clone(),
                format!("{name} expects {} arguments", template.inputs.len()),
            ));
        }

        let mut bindings = vec![None; template.parameters.len()];
        if let Some(expected) = expected {
            template
                .output
                .infer(aliases, &mut bindings, expected, span)?;
        }
        let mut values = Vec::new();
        for (input, arg) in template.inputs.iter().zip(args) {
            let id = match input {
                Input::Value(pattern) => {
                    let id = self.expr_with_type(arg, pattern.substitute(aliases, &bindings)?)?;
                    pattern.infer(aliases, &mut bindings, self.ty(id), &arg.span)?;
                    id
                }
                Input::Slice(i) => {
                    let expected = bindings[*i].map(|ty| slice(ty, &arg.span)).transpose()?;
                    let id = self.expr_with_type(arg, expected)?;
                    let ty = self.ty(id);
                    let Some(element @ (Ty::Record(_) | Ty::Parameter(_))) = ty.literal_element()
                    else {
                        return Err(Error::new(
                            arg.span.clone(),
                            format!(
                                "expected a slice of a Copy struct, found {}",
                                ty.name(aliases)
                            ),
                        ));
                    };
                    Pattern::Parameter(*i).infer(aliases, &mut bindings, element, &arg.span)?;
                    id
                }
                Input::Callback { .. } => {
                    if !matches!(arg.kind, Kind::Name(_)) {
                        return Err(Error::new(arg.span.clone(), "expected a named callback"));
                    }
                    continue;
                }
            };
            values.push(id);
        }
        let types = bindings.into_iter().map(Option::unwrap).collect::<Vec<_>>();
        for (&formal, &ty) in template.abstract_types.iter().zip(&types) {
            if !matches!(formal, Ty::Parameter(ParameterType::Copy(_))) {
                continue;
            }
            match ty {
                Ty::Record(r) if aliases.records.get(r).copy => {}
                Ty::Parameter(ParameterType::Copy(_)) => {}
                _ => {
                    return Err(Error::new(
                        span.clone(),
                        format!("{} does not implement Copy", ty.name(aliases)),
                    ));
                }
            }
        }
        let inputs = values.iter().map(|&id| self.ty(id)).collect::<Vec<_>>();
        // Every type parameter occurs in the inputs. Identical concrete
        // parameter types therefore identify exactly one specialization.
        let existing = self
            .signatures
            .iter()
            .chain(self.pending.iter().map(|(s, _)| s))
            .enumerate()
            .find(|(_, s)| {
                s.span == template.header.span && s.params.iter().map(|(_, ty)| ty).eq(&inputs)
            });
        let (function, signature) = if let Some((id, signature)) = existing {
            (id, signature.clone())
        } else {
            let mut ancestors = Vec::new();
            if let Some(caller) = &self.instance.generic {
                ancestors.clone_from(&caller.ancestors);
                ancestors.push(caller.name.clone());
                if ancestors.contains(name) {
                    return Err(Error::new(
                        span.clone(),
                        "recursive calls cannot change the type arguments",
                    ));
                }
            }
            let instance = Specialization {
                name: name.clone(),
                types,
                ancestors,
            };
            let signature = instance.signature(self.defs, &mut self.pending_services)?;
            let id = self.signatures.len() + self.pending.len();
            self.pending
                .push((signature.clone(), PendingBody::Generic(instance)));
            (id, signature)
        };
        let mut providers = self.call_providers(
            std::borrow::Cow::Borrowed(&signature.needs),
            span,
            name,
            &Route::Bare,
        )?;
        for callback in &signature.callbacks {
            providers.push(self.callback_argument(
                &signature,
                callback,
                &args[callback.position],
                &values,
                false,
            )?);
        }
        Ok((
            signature.result,
            Op::Call(
                Target::Function(Call {
                    function,
                    providers,
                }),
                values,
                None,
            ),
        ))
    }
}
