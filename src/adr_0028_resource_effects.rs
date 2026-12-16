use crate::{
    data::Signature,
    effects::{Definitions, Effect},
};

pub fn allowed(needs: &[Effect], effect: Effect) -> bool {
    needs.contains(&effect)
        || match effect {
            Effect::File(op, mut scope) => {
                scope.grant = None;
                needs.contains(&Effect::File(op, scope))
            }
            Effect::Alloc(Some(_)) => needs.contains(&Effect::Alloc(None)),
            Effect::Free(Some(_)) => needs.contains(&Effect::Free(None)),
            _ => false,
        }
}

pub fn describe(defs: &Definitions, caller: &Signature, effect: Effect) -> String {
    let name = defs.name(effect);
    match effect {
        Effect::User(id)
            if let Some(policy) = &caller.policy
                && let Some(family) = defs.families.symbolic(id) =>
        {
            format!("{family}<{}>", policy.name)
        }
        Effect::File(_, mut scope) => {
            // A locally bound grant cannot be named in the function signature.
            if scope
                .grant
                .is_some_and(|i| i >= caller.file_parameters.len())
            {
                scope.grant = None;
            }
            format!(
                "{name}<{}>",
                scope.name(&defs.aliases, &caller.file_parameters)
            )
        }
        Effect::Raise(member) => format!("Raise<{}>", member.name(&defs.aliases)),
        Effect::Alloc(Some(i)) | Effect::Free(Some(i)) => caller
            .brands
            .get(i)
            .map_or_else(|| name.into(), |brand| format!("{name}<{brand}>")),
        _ => name.into(),
    }
}
