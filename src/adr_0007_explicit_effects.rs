pub mod sources;

use crate::{
    data::{Signature, Span},
    diagnostic::{Error, Result},
    effects::{Definitions, Effect, Provider},
};

pub fn require(
    definitions: &Definitions,
    caller: &Signature,
    active: &[(Effect, usize)],
    effects: &[Effect],
    site: &Span,
    operation: &str,
) -> Result<Vec<Provider>> {
    let mut providers = Vec::new();
    for &effect in effects {
        // ADR 0005 checks the complete call graph so a missing permission
        // can point through helpers to the suspending declaration.
        if effect == Effect::Suspend {
            continue;
        }
        if let Some(&(_, slot)) = active.iter().rev().find(|(e, _)| *e == effect) {
            providers.push(Provider::Local(slot));
        } else if !crate::resources::allowed(&caller.needs, effect) {
            let name = crate::resources::describe(definitions, caller, effect);
            return Err(
                Error::new(site.clone(), format!("{operation} requires {name}")).related(
                    caller.span.clone(),
                    format!("{} does not declare {name}", caller.name),
                ),
            );
        } else if let Effect::User(_) = effect {
            let slot = caller
                .needs
                .iter()
                .filter(|e| matches!(e, Effect::User(_)))
                .position(|e| *e == effect)
                .unwrap();
            providers.push(Provider::Parameter(slot));
        }
    }
    Ok(providers)
}
