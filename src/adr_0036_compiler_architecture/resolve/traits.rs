use super::*;
use crate::{
    adr_0006_traits_and_effects::{Implementation, ReceiverEffects, Trait},
    data::ResultShape,
    syntax::Parameter,
};

fn method(defs: &Definitions, mut header: Header) -> Result<Signature> {
    if !matches!(header.params.first(),Some(Parameter::Value {name,ty,..}) if name=="self" && matches!(ty.name.as_str(),"&Self"|"&mut Self") && ty.bound.is_none())
    {
        return Err(Error::new(header.span, "a trait method starts with &self"));
    }
    let Parameter::Value { ty, .. } = header.params.remove(0) else {
        unreachable!()
    };
    let mutable = ty.name == "&mut Self";
    if !header.generics.is_empty() {
        return Err(Error::new(
            header.span,
            "trait methods currently require a non-generic signature",
        ));
    }
    let mut sig = signature(defs, header, &[])?;
    sig.parameter_type_starts.insert(0, ty.span.start);
    if mutable {
        sig.receiver_access = crate::ownership::Access::Exclusive;
    }
    if sig.can_raise() {
        sig.outcome()?;
    }
    let success = match sig.result {
        Ty::Result(shape, _) => Some(shape),
        Ty::Optional(crate::data::OptionItem::U8) => Some(ResultShape::OptionalByte),
        ty => ResultShape::from_value(ty),
    };
    if sig
        .params
        .iter()
        .any(|(n, ty)| n == "self" || matches!(ty, Ty::ByteRef(..)))
        || !sig.limits.is_empty()
        || !sig.predicates.is_empty()
        || !sig.owners.is_empty()
        || !sig.file_parameters.is_empty()
        || sig.result_predicate.is_some()
    {
        return Err(Error::new(
            sig.span,
            "trait methods take values or byte slices and permit count bounds only on results",
        ));
    }
    if sig.result.owns_resource() || sig.result.borrowed_view() {
        return Err(Error::new(
            sig.span,
            "a trait method cannot return a borrowed view or a resource owner",
        ));
    }
    if !matches!(
        success,
        Some(
            ResultShape::Scalar(_)
                | ResultShape::OptionalByte
                | ResultShape::Union(_)
                | ResultShape::Enum(_)
                | ResultShape::Record(_)
        )
    ) {
        return Err(Error::new(
            sig.span,
            "a trait method returns a scalar, Option<u8>, fieldless enum, scalar union or plain struct, directly or in Result",
        ));
    }
    Ok(sig)
}

// A consuming method must still own the declared type after signature resolution.
fn method_receiver(
    defs: &Definitions,
    name: &str,
    scope: &Scope<'_>,
    header: &Header,
) -> Result<Option<Ty>> {
    let Some(Parameter::Value {
        name: receiver, ty, ..
    }) = header.params.first()
    else {
        return Err(Error::new(header.span.clone(), "a method needs a receiver"));
    };
    let Scope::Method(record) = scope else {
        if receiver != "self" || ty.name != "(self)" {
            return Err(Error::new(
                ty.span.clone(),
                format!("start methods on {name} with self to copy the enum value"),
            ));
        }
        return Ok(None);
    };
    if ty.bound.is_none()
        && defs
            .aliases
            .record(&ty.name)
            .is_some_and(|r| r.id == record.id)
    {
        return Ok(Some(Ty::Record(*record)));
    }
    let permission = defs.aliases.permission(ty).and_then(Ty::record);
    if receiver != "self"
        || (!matches!(ty.name.as_str(), "&Self" | "&mut Self") && permission.is_none())
    {
        return Err(Error::new(
            ty.span.clone(),
            format!("start a method with &self, self only {{ &field }} or an owned {name}"),
        ));
    }
    if let Some(selected) = permission
        && defs.aliases.records.get(selected).root != record.id
    {
        return Err(Error::new(
            ty.span.clone(),
            format!("expected a permission for {name}"),
        ));
    }
    Ok(None)
}

impl Resolved {
    pub(super) fn inherent(
        &mut self,
        name: String,
        brand: Option<String>,
        methods: Vec<Function>,
        span: Span,
    ) -> Result<()> {
        use crate::adr_0022_receiver_fields::MethodRoot;
        let aliases = &self.defs.aliases;
        let (root, declaration, receiver) = if let Some(mut record) = aliases.record(&name) {
            let declaration = aliases.records.get(record);
            if declaration.root != record.id {
                return Err(Error::new(span, "declare methods on the original struct"));
            }
            if brand.is_some() && record.two_brands() {
                return Err(Error::new(
                    span,
                    "an impl can name only one allocator identity",
                ));
            }
            if brand.is_some() && !record.has_storage() {
                return Err(Error::new(
                    span,
                    format!("{name} has no allocator identity"),
                ));
            }
            record.brands = [brand.as_ref().map(|_| 0), None];
            (
                MethodRoot::Record(record.id),
                declaration.span.clone(),
                Scope::Method(record),
            )
        } else if let Some(id) = aliases.value_enum(&name) {
            if brand.is_some() {
                return Err(Error::new(
                    span,
                    format!("{name} has no allocator identity"),
                ));
            }
            (
                MethodRoot::Enum(id),
                aliases.enum_span(id).clone(),
                Scope::EnumMethod(id),
            )
        } else {
            return Err(Error::new(
                span,
                format!("expected a struct or fieldless enum, found {name}"),
            ));
        };
        if !aliases.visibility.same_crate(&span, &declaration) {
            return Err(Error::new(
                span,
                format!("inherent methods belong to the crate defining {name}"),
            )
            .related(declaration, "type declared here"));
        }
        for mut method in methods {
            let header = &mut method.header;
            if let Some(name) = &brand {
                header.generics.insert(
                    0,
                    crate::syntax::Generic {
                        arguments: vec![],
                        name: name.clone(),
                        bound: None,
                    },
                );
            }
            let owner = method_receiver(&self.defs, &name, &receiver, header)?;
            let short = header.name.clone();
            if self
                .defs
                .methods
                .iter()
                .any(|m| m.root == root && m.name == short)
            {
                return Err(Error::new(
                    header.span.clone(),
                    format!("duplicate method {name}.{short}"),
                ));
            }
            header.name = format!("{name}.{short}");
            let sig = scoped_signature(&self.defs, method.header, &[], receiver)?;
            if let Some(owner) = owner
                && sig.params[0].1 != owner
            {
                return Err(Error::new(
                    sig.span,
                    format!("the first parameter must own the {name} declared by this impl"),
                ));
            }
            if sig.slices.is_some()
                || sig
                    .params
                    .iter()
                    .any(|(_, t)| matches!(t, Ty::Receiver(..)))
            {
                return Err(Error::new(
                    sig.span,
                    "methods cannot take trait parameters or return slice pairs",
                ));
            }
            let visibility = &self.defs.aliases.visibility;
            let scope =
                visibility.member_scope(method.public || !visibility.modular, sig.span.start);
            let function = self.add(sig, method.body);
            self.defs
                .methods
                .push(crate::adr_0022_receiver_fields::Method {
                    scope,
                    root,
                    name: short,
                    function,
                });
        }
        Ok(())
    }

    pub(super) fn declare_trait(
        &mut self,
        name: String,
        parameters: Vec<String>,
        headers: Vec<Header>,
        span: Span,
    ) -> Result<()> {
        if headers.is_empty() {
            return Err(Error::new(span, "a trait needs at least one method"));
        }
        let mut methods = Vec::<Signature>::new();
        for (i, var) in parameters.iter().enumerate() {
            if parameters[..i].contains(var)
                || self.defs.effect(var).is_some()
                || self.defs.families.contains(var)
            {
                return Err(Error::new(span, "trait effect parameter must be fresh"));
            }
        }
        for mut header in headers {
            if methods.iter().any(|sig| sig.name == header.name) {
                return Err(Error::new(
                    header.span,
                    format!("duplicate trait method {}", header.name),
                ));
            }
            let mut uses = ReceiverEffects::default();
            for (slot, var) in parameters.iter().enumerate() {
                if take_parameter(&mut header, var)? {
                    uses.required.insert(slot);
                }
            }
            let mut sig = method(&self.defs, header)?;
            sig.receiver_effects = uses;
            methods.push(sig);
        }
        if (0..parameters.len()).any(|i| {
            !methods
                .iter()
                .any(|m| m.receiver_effects.required.contains(&i))
        }) {
            return Err(Error::new(span, "unused trait effect parameter"));
        }
        self.defs.traits.push(Trait {
            span,
            parameters,
            name,
            methods,
            implementations: vec![],
        });
        Ok(())
    }

    pub(super) fn implement(
        &mut self,
        bound: String,
        effects: Vec<Vec<crate::syntax::Need>>,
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
        let declaration = self.defs.aliases.records.get(record);
        let trait_site = &self.defs.traits[id].span;
        let visibility = &self.defs.aliases.visibility;
        if !visibility.same_crate(&span, trait_site)
            && !visibility.same_crate(&span, &declaration.span)
        {
            return Err(Error::new(
                span,
                format!("impl {bound} for {name} requires a local trait or a local struct"),
            )
            .related(trait_site.clone(), "trait declared in another crate")
            .related(declaration.span.clone(), "struct declared in another crate"));
        }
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
        if effects.len() != self.defs.traits[id].parameters.len() {
            return Err(Error::new(
                span,
                format!("wrong number of effect arguments for {bound}"),
            ));
        }
        let effects = effects
            .into_iter()
            .map(|set| resolve_needs(&self.defs, set, None, &[], &[]))
            .collect::<Result<Vec<_>>>()?;
        if effects.iter().flatten().any(|e| e.raised().is_some()) {
            return Err(Error::new(
                span,
                "trait effect arguments require NoRaise, declare exits on the method",
            ));
        }
        // The trait's bound applies even when the implementation uses less.
        let contract = &self.defs.traits[id];
        for method in &contract.methods {
            for &slot in &method.receiver_effects.required {
                crate::restrictions::needs(method, &self.defs, &effects[slot]).map_err(|e| {
                    e.related(
                        span.clone(),
                        format!("{} fixed here", contract.parameters[slot]),
                    )
                })?;
            }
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
            if !sig.same_exits(decl) {
                return Err(Error::new(
                    sig.span,
                    format!("control effects must match {bound}.{}", sig.name),
                )
                .related(
                    decl.span.clone(),
                    "declare the same Panic and Raise effects here and on the method",
                ));
            }
            for &effect in &sig.needs {
                if !crate::resources::allowed(&decl.needs, effect)
                    && !decl
                        .receiver_effects
                        .required
                        .iter()
                        .any(|&slot| crate::resources::allowed(&effects[slot], effect))
                {
                    let effect = crate::resources::describe(&self.defs, &sig, effect);
                    return Err(Error::new(
                        sig.span,
                        format!(
                            "{name}.{} requires {effect} beyond the {bound} contract",
                            sig.name
                        ),
                    )
                    .related(decl.span.clone(), "trait method declared here"));
                }
            }
            crate::restrictions::require(&sig, decl, &sig.span)?;
            if sig.receiver_access != decl.receiver_access || !sig.matches_operation(decl) {
                return Err(Error::new(
                    sig.span,
                    format!("method does not match {bound}.{}", sig.name),
                )
                .related(decl.span.clone(), "trait method declared here"));
            }
            sig.name = format!("{bound}<{name}>.{}", sig.name);
            let mut receiver = record;
            receiver.brands = [None; 2];
            // The declaration counts explicit arguments. The body also has self in slot zero.
            if let Some((bound, _)) = &mut sig.result_bound {
                *bound = bound.substitute(|i| crate::adr_0042_reusable_indices::Limit::Slot(i + 1));
            }
            sig.params.insert(
                0,
                (
                    "self".into(),
                    Ty::SelfRef(
                        receiver,
                        if sig.receiver_access == crate::ownership::Access::Exclusive {
                            self.defs
                                .aliases
                                .writes
                                .intern((0..receiver.width).collect())
                        } else {
                            None
                        },
                    ),
                ),
            );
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
            effects,
            record,
            methods,
            span,
        });
        Ok(())
    }
}

fn take_parameter(header: &mut Header, variable: &str) -> Result<bool> {
    let count = header.needs.len();
    header
        .needs
        .retain(|n| n.ty.name != variable || !n.ty.args.is_empty() || n.ty.bound.is_some());
    match count - header.needs.len() {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Error::new(
            header.span.clone(),
            "duplicate trait effect parameter in needs",
        )),
    }
}
pub(super) fn parameter(defs: &Definitions, header: &mut Header) -> Result<ReceiverEffects> {
    let mut effects = ReceiverEffects::default();
    let mut variables = Vec::new();
    for g in &header.generics {
        let Some((bound, site)) = &g.bound else {
            continue;
        };
        let Some(t) = defs.traits.iter().find(|t| t.name == *bound) else {
            if !g.arguments.is_empty() {
                return Err(Error::new(
                    site.clone(),
                    "expected an effect-parameterized trait",
                ));
            }
            continue;
        };
        if t.parameters.len() != g.arguments.len() {
            return Err(Error::new(
                site.clone(),
                format!("wrong number of effect arguments for {bound}"),
            ));
        }
        let mut arguments = vec![];
        for v in &g.arguments {
            if defs.effect(v).is_some()
                || defs.families.contains(v)
                || header
                    .generics
                    .iter()
                    .filter(|p| {
                        p.name == *v && p.bound.as_ref().is_none_or(|(b, _)| b == "NoRaise")
                    })
                    .count()
                    != 1
            {
                return Err(Error::new(
                    site.clone(),
                    "declare a fresh trait effect parameter",
                ));
            }
            if header
                .params
                .iter()
                .any(|p| matches!(p, Parameter::Callback{variable:Some(s),..} if s==v))
            {
                return Err(Error::new(
                    site.clone(),
                    "a fixed trait argument cannot be widened by callback inference, use a separate effect parameter",
                ));
            }
            let slot = variables
                .iter()
                .position(|name| name == v)
                .unwrap_or_else(|| {
                    variables.push(v.clone());
                    variables.len() - 1
                });
            arguments.push(slot);
        }
        let position = header
            .params
            .iter()
            .filter_map(|p| match p {
                Parameter::Value { ty, .. } => Some(&ty.name),
                _ => None,
            })
            .position(|ty| {
                ty.strip_prefix("&mut ").or_else(|| ty.strip_prefix('&')) == Some(&g.name)
            });
        if let Some(position) = position {
            effects.bindings.insert(position, arguments);
        }
    }
    header.generics.retain(|g| !variables.contains(&g.name));
    for (slot, var) in variables.iter().enumerate() {
        if take_parameter(header, var)? {
            effects.required.insert(slot);
        }
    }
    effects.variables = variables;
    Ok(effects)
}
