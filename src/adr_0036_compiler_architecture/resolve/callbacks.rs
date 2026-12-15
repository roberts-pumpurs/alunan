use super::*;
use crate::{data::Callback, syntax::Parameter};
use std::collections::BTreeSet;

// A callback is a single operation with no saved continuation. Its effect
// variable is bound by the caller. Equal function types share a service
// interface so a callback can pass through several generic helpers.
pub(super) fn resolve(defs: &mut Definitions, mut header: Header) -> Result<Signature> {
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
            params,
            result,
            variable,
            span,
        } = param
        else {
            header.params.push(param);
            continue;
        };
        binding(defs, &name, &span)?;
        if header.name == "main" {
            return Err(Error::new(span, "main has no host callback arguments"));
        }
        if let Some(var) = &variable {
            if !header.brands.contains(var) || defs.effect(var).is_some() {
                return Err(Error::new(
                    span,
                    format!(
                        "declare a fresh effect parameter `{var}` on {}",
                        header.name
                    ),
                ));
            }
            variables.insert(var.clone());
        }
        let op = signature(
            defs,
            Header {
                name: "invoke".into(),
                brands: vec![],
                needs: vec![],
                from: vec![],
                params: params
                    .into_iter()
                    .enumerate()
                    .map(|(i, ty)| Parameter::Value {
                        mutable: false,
                        name: format!("arg{i}"),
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
            },
            &[],
        )?;
        let service = defs
            .services
            .iter()
            .position(|s| s.callback && op.matches_operation(&s.operations[0]))
            .unwrap_or_else(|| {
                let id = defs.services.len();
                defs.services.push(Service {
                    name: format!("callback {id}"),
                    callback: true,
                    operations: vec![op],
                });
                id
            });
        callbacks.push(Callback {
            position,
            name,
            service,
            variable,
        });
    }
    for variable in &variables {
        let declared = header
            .needs
            .iter()
            .filter(|t| t.name == *variable && t.args.is_empty() && t.bound.is_none())
            .count();
        if declared != 1 || header.brands.iter().filter(|n| *n == variable).count() != 1 {
            return Err(Error::new(
                header.span,
                format!("declare effect parameter `{variable}` once and include it once in needs"),
            ));
        }
    }
    header.brands.retain(|n| !variables.contains(n));
    header
        .needs
        .retain(|t| !variables.contains(&t.name) || !t.args.is_empty() || t.bound.is_some());
    let mut sig = signature(defs, header, &[])?;
    sig.callbacks = callbacks;
    Ok(sig)
}
