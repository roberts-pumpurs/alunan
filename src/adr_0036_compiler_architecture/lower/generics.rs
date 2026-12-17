use super::super::resolve::{Scope, scoped_signature};
use super::*;
use crate::{
    aliases::generics::{GenericFunction, Pattern, specialized_name},
    syntax::TypeName,
};

#[derive(Clone)]
pub(crate) struct Specialization {
    pub name: String,
    pub types: Vec<Ty>,
    ancestors: Vec<String>,
}

impl Specialization {
    pub(in super::super) fn abstract_body(
        defs: &Definitions,
        template: &GenericFunction,
    ) -> Result<(Self, Signature)> {
        let types = (0..template.parameters.len())
            .map(Ty::Parameter)
            .collect::<Vec<_>>();
        let bindings = types.iter().copied().map(Some).collect::<Vec<_>>();
        let apply = |p: &Pattern| Ok(p.substitute(&defs.aliases, &bindings)?.unwrap());
        let inputs = template
            .inputs
            .iter()
            .map(apply)
            .collect::<Result<Vec<_>>>()?;
        let result = apply(&template.output)?;
        let instance = Self {
            name: template.header.name.clone(),
            types,
            ancestors: vec![],
        };
        let signature = instance.signature(defs, &inputs, result)?;
        Ok((instance, signature))
    }

    fn signature(&self, defs: &Definitions, inputs: &[Ty], result: Ty) -> Result<Signature> {
        let mut header = defs.generic_functions[&self.name].header.clone();
        header.name = specialized_name(&defs.aliases, &self.name, &self.types);
        let signature = scoped_signature(defs, header, &[], Scope::Specialization(inputs, result))?;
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
        for (pattern, arg) in template.inputs.iter().zip(args) {
            let id = self.expr_with_type(arg, pattern.substitute(aliases, &bindings)?)?;
            pattern.infer(aliases, &mut bindings, self.ty(id), &arg.span)?;
            values.push(id);
        }
        let inputs = values.iter().map(|&id| self.ty(id)).collect::<Vec<_>>();
        let result = template.output.substitute(aliases, &bindings)?.unwrap();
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
        let (function, needs) = if let Some((id, signature)) = existing {
            (id, signature.needs.clone())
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
            let types = bindings.into_iter().map(Option::unwrap).collect::<Vec<_>>();
            let instance = Specialization {
                name: name.clone(),
                types,
                ancestors,
            };
            let signature = instance.signature(self.defs, &inputs, result)?;
            let needs = signature.needs.clone();
            let id = self.signatures.len() + self.pending.len();
            self.pending
                .push((signature, PendingBody::Generic(instance)));
            (id, needs)
        };
        let providers =
            self.call_providers(std::borrow::Cow::Owned(needs), span, name, &Route::Bare)?;
        Ok((
            result,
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
