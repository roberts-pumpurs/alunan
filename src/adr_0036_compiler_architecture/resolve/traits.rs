use super::*;
use crate::{
    adr_0006_traits_and_effects::{Implementation, Trait},
    syntax::Parameter,
};

fn method(defs: &Definitions, mut header: Header) -> Result<Signature> {
    if !matches!(header.params.first(),Some(Parameter::Value {name,ty,..}) if name=="self" && ty.name=="&Self")
    {
        return Err(Error::new(header.span, "a trait method starts with &self"));
    }
    header.params.remove(0);
    if !header.generics.is_empty() || !header.needs.is_empty() {
        return Err(Error::new(
            header.span,
            "trait methods currently require a pure, non-generic signature",
        ));
    }
    let sig = signature(defs, header, &[])?;
    if sig
        .params
        .iter()
        .any(|(n, ty)| n == "self" || matches!(ty, Ty::ByteArray | Ty::ByteRef(..)))
        || !sig.limits.is_empty()
        || !sig.predicates.is_empty()
        || !matches!(sig.result, Ty::Usize | Ty::Bool | Ty::U8 | Ty::Unit)
        || sig.result_bound.is_some()
    {
        return Err(Error::new(
            sig.span,
            "trait methods currently take values and return an unrefined scalar",
        ));
    }
    Ok(sig)
}

impl Resolved {
    pub(super) fn declare_trait(
        &mut self,
        name: String,
        headers: Vec<Header>,
        span: Span,
    ) -> Result<()> {
        if headers.is_empty() {
            return Err(Error::new(span, "a trait needs at least one method"));
        }
        let mut methods = Vec::<Signature>::new();
        for header in headers {
            if methods.iter().any(|sig| sig.name == header.name) {
                return Err(Error::new(
                    header.span,
                    format!("duplicate trait method {}", header.name),
                ));
            }
            methods.push(method(&self.defs, header)?);
        }
        self.defs.traits.push(Trait {
            name,
            methods,
            implementations: vec![],
        });
        Ok(())
    }

    pub(super) fn implement(
        &mut self,
        bound: String,
        name: String,
        functions: Vec<Function>,
        span: Span,
    ) -> Result<()> {
        let id = self
            .defs
            .traits
            .iter()
            .position(|t| t.name == bound)
            .ok_or_else(|| Error::new(span.clone(), format!("unknown trait {bound}")))?;
        let record =
            self.defs.aliases.record(&name).ok_or_else(|| {
                Error::new(span.clone(), format!("expected a struct, found {name}"))
            })?;
        if let Some(first) = self.defs.traits[id]
            .implementations
            .iter()
            .find(|i| i.record.id == record.id)
        {
            return Err(
                Error::new(span, format!("{name} already implements {bound}"))
                    .related(first.span.clone(), "first implementation"),
            );
        }
        let mut slots = vec![None; self.defs.traits[id].methods.len()];
        for f in functions {
            let mut sig = method(&self.defs, f.header)?;
            let Some((slot, decl)) = self.defs.traits[id]
                .methods
                .iter()
                .enumerate()
                .find(|(_, m)| m.name == sig.name)
            else {
                return Err(Error::new(
                    sig.span,
                    format!("{bound} has no method {}", sig.name),
                ));
            };
            if slots[slot].is_some() {
                return Err(Error::new(
                    sig.span,
                    format!("duplicate implementation of {}", sig.name),
                ));
            }
            if !sig.matches_operation(decl) {
                return Err(Error::new(
                    sig.span,
                    format!("method does not match {bound}.{}", sig.name),
                )
                .related(decl.span.clone(), "trait method declared here"));
            }
            sig.name = format!("{bound}<{name}>.{}", sig.name);
            sig.params.insert(0, ("self".into(), Ty::SelfRef(record)));
            slots[slot] = Some(self.add(sig, f.body));
        }
        let methods = slots
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                m.ok_or_else(|| {
                    Error::new(
                        span.clone(),
                        format!("missing {bound}.{}", self.defs.traits[id].methods[i].name),
                    )
                })
            })
            .collect::<Result<_>>()?;
        self.defs.traits[id].implementations.push(Implementation {
            record,
            methods,
            span,
        });
        Ok(())
    }
}
