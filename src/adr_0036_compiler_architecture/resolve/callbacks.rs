use super::*;
use crate::{
    data::{Callback, CallbackEffects},
    syntax::Parameter,
};
use std::collections::BTreeSet;

impl Header {
    pub(crate) fn callback(
        name: String,
        lifetimes: Vec<(String, Span)>,
        params: Vec<TypeName>,
        result: Option<TypeName>,
        forbids: Vec<String>,
        span: Span,
    ) -> Self {
        Self {
            forbids,
            name,
            generics: lifetimes
                .into_iter()
                .map(|(name, _)| crate::syntax::Generic {
                    arguments: vec![],
                    name,
                    bound: None,
                })
                .collect(),
            needs: vec![],
            from: vec![],
            params: params
                .into_iter()
                .enumerate()
                .map(|(i, ty)| Parameter::Value {
                    mutable: false,
                    name: format!("arg{i}"),
                    site: ty.span.clone(),
                    ty,
                })
                .collect(),
            result: result.unwrap_or_else(|| TypeName {
                name: "Unit".into(),
                bound: None,
                args: vec![],
                span: span.clone(),
            }),
            span,
        }
    }
}

pub(in super::super) fn callback_binding(
    defs: &Definitions,
    name: &str,
    span: &Span,
) -> Result<()> {
    binding(defs, name, span)?;
    if matches!(name, "bytes" | "utf8") {
        return Err(Error::new(
            span.clone(),
            format!("reserved text conversion `{name}`"),
        ));
    }
    Ok(())
}

pub(in super::super) fn service(
    existing: &[Service],
    pending: &mut Vec<Service>,
    op: Signature,
) -> usize {
    if let Some(id) = existing.iter().chain(pending.iter()).position(|s| {
        s.callback
            && op.forbids == s.operations[0].forbids
            && s.operations[0].needs == op.needs
            && op.matches_operation(&s.operations[0])
    }) {
        return id;
    }
    let id = existing.len() + pending.len();
    pending.push(Service {
        name: format!("callback {id}"),
        callback: true,
        operations: vec![op],
    });
    id
}

fn storage_argument<'a>(defs: &Definitions, ty: &'a TypeName) -> Option<&'a str> {
    let source = match (ty.name.as_str(), ty.args.as_slice()) {
        ("Result", [value, error]) => {
            crate::adr_0019_cleanup_ownership::recovery(error).map_or(value, |pair| pair.owner)
        }
        _ => ty,
    };
    if source.name == "(,)"
        && let [first, _] = source.args.as_slice()
    {
        return storage_argument(defs, first);
    }
    let name = source.name.strip_prefix("&mut ").unwrap_or(&source.name);
    if name == "Sequence"
        && let [_, brand] = source.args.as_slice()
    {
        return Some(&brand.name);
    }
    let [arg] = source.args.as_slice() else {
        return None;
    };
    (matches!(name, "Buffer" | "String" | "Allocator")
        || defs.aliases.record(name).is_some_and(|r| r.has_storage()))
    .then_some(&arg.name)
}

// A callback is a single operation with no saved continuation. Its effect
// variable is bound by the caller. Equal function types share a service
// interface so a callback can pass through several generic helpers.
pub(super) fn resolve(defs: &mut Definitions, mut header: Header) -> Result<Signature> {
    let receiver_effects = super::traits::parameter(defs, &mut header)?;
    let mut callbacks = Vec::new();
    let mut variables = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (position, param) in std::mem::take(&mut header.params).into_iter().enumerate() {
        let name = match &param {
            Parameter::Callback { name, .. } | Parameter::Value { name, .. } => name,
        };
        if !names.insert(name.clone()) {
            return Err(Error::new(header.span, "duplicate parameter"));
        }
        let Parameter::Callback {
            name,
            lifetimes,
            params,
            result,
            variable,
            forbids,
            span,
        } = param
        else {
            header.params.push(param);
            continue;
        };
        callback_binding(defs, &name, &span)?;
        if header.name == "main" {
            return Err(Error::new(span, "main has no host callback arguments"));
        }
        let effects = if let Some(var) = &variable {
            let Some(generic) = header.generics.iter().find(|g| {
                g.name == *var && defs.effect(var).is_none() && !defs.families.contains(var)
            }) else {
                return Err(Error::new(
                    span,
                    format!(
                        "declare a fresh effect parameter `{var}` on {}",
                        header.name
                    ),
                ));
            };
            variables.insert(var.clone());
            match &generic.bound {
                Some((bound, site)) if bound == "NoRaise" => CallbackEffects::NoRaise(site.clone()),
                Some((bound, site)) => {
                    return Err(Error::new(
                        site.clone(),
                        format!("unknown effect bound `{bound}`, expected `NoRaise`"),
                    ));
                }
                None => CallbackEffects::Open(var.clone()),
            }
        } else {
            CallbackEffects::Pure
        };
        // Number identities in first-use order so renaming or reordering
        // the enclosing generics leaves the shared service type unchanged.
        let mut brands = Vec::new();
        let mut files = Vec::new();
        for ty in &params {
            for arg in crate::adr_0031_grant_identity::arguments(&defs.aliases, ty) {
                if header
                    .generics
                    .iter()
                    .any(|g| g.bound.is_none() && g.name == arg.name)
                    && !files.contains(&arg.name)
                {
                    files.push(arg.name.clone());
                }
            }
            if let Some(name) = storage_argument(defs, ty)
                && !brands.iter().any(|b| b == name)
            {
                brands.push(name.to_owned());
            }
        }
        let mut operation = Header::callback(
            name.clone(),
            lifetimes,
            params,
            result,
            forbids,
            span.clone(),
        );
        crate::adr_0024_permission_aliases::name_sources(&mut operation)?;
        operation.generics.extend(
            brands
                .iter()
                .chain(&files)
                .map(|name| crate::syntax::Generic {
                    arguments: vec![],
                    name: name.clone(),
                    bound: None,
                }),
        );
        operation.name = "invoke".into();
        let op = signature(defs, operation, &[])?;
        if op
            .params
            .iter()
            .map(|(_, ty)| *ty)
            .chain([op.result])
            .any(|ty| ty.record().is_some_and(|r| r.two_brands()))
        {
            return Err(Error::new(
                op.span,
                "each callback parameter or return value can carry only one allocator identity",
            ));
        }
        if let CallbackEffects::Open(var) = &effects
            && op.result.owns_resource()
            && !matches!(op.result, Ty::Result(..))
        {
            return Err(Error::new(
                op.span,
                format!("a callback returning storage requires `{var}: NoRaise`"),
            ));
        }
        if let CallbackEffects::Open(var) = &effects
            && matches!(op.result, Ty::Result(..))
        {
            return Err(Error::new(
                op.span,
                format!(
                    "a Result callback can also raise, declare `{var}: NoRaise` to keep failures in the Result"
                ),
            ));
        }
        let service = service(&[], &mut defs.services, op);
        callbacks.push((
            brands,
            files,
            Callback {
                brand_inputs: Vec::new(),
                file_inputs: Vec::new(),
                span,
                position,
                name,
                service,
                effects,
            },
        ));
    }
    for variable in &variables {
        let declared = header
            .needs
            .iter()
            .map(|need| &need.ty)
            .filter(|t| t.name == *variable && t.args.is_empty() && t.bound.is_none())
            .count();
        if declared != 1
            || header
                .generics
                .iter()
                .filter(|g| &g.name == variable)
                .count()
                != 1
        {
            return Err(Error::new(
                header.span,
                format!("declare effect parameter `{variable}` once and include it once in needs"),
            ));
        }
    }
    header.generics.retain(|g| !variables.contains(&g.name));
    header.needs.retain(|need| {
        let t = &need.ty;
        !variables.contains(&t.name) || !t.args.is_empty() || t.bound.is_some()
    });
    let mut sig = signature(defs, header, &[])?;
    sig.receiver_effects = receiver_effects;
    for (brands, files, mut callback) in callbacks {
        let op = &defs.services[callback.service].operations[0];
        for (index, name) in files.into_iter().enumerate() {
            if let Some(outer) = sig.file_parameters.iter().find(|p| p.name == name)
                && op.file_parameters[index].role != outer.role
            {
                return Err(Error::new(
                    callback.span.clone(),
                    format!("callback uses `{name}` as both a grant and a policy"),
                ));
            }
            let input = sig
                .params
                .iter()
                .enumerate()
                .find_map(|(input, (_, ty))| {
                    ty.file_scopes()
                        .position(|s| s.slots().any(|i| sig.file_parameters[i].name == name))
                        .map(|scope| (input, scope))
                })
                .ok_or_else(|| {
                    Error::new(
                        callback.span.clone(),
                        format!("no parameter supplies callback file policy `{name}`"),
                    )
                })?;
            callback.file_inputs.push(input);
        }
        for name in brands {
            let input = sig
                .params
                .iter()
                .position(|(_, ty)| identity::parameter(*ty).is_some_and(|i| sig.brands[i] == name))
                .ok_or_else(|| {
                    Error::new(
                        callback.span.clone(),
                        format!("no parameter supplies callback allocator identity `{name}`"),
                    )
                })?;
            callback.brand_inputs.push(input);
        }
        sig.callbacks.push(callback);
    }
    Ok(sig)
}
