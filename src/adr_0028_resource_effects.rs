use crate::{
    data::Signature,
    effects::{Definitions, Effect},
};

pub fn allowed(needs: &[Effect], effect: Effect) -> bool {
    needs.contains(&effect)
        || match effect {
            Effect::Alloc(Some(_)) => needs.contains(&Effect::Alloc(None)),
            Effect::Free(Some(_)) => needs.contains(&Effect::Free(None)),
            _ => false,
        }
}

pub fn describe(defs: &Definitions, caller: &Signature, effect: Effect) -> String {
    let name = defs.name(effect);
    match effect {
        Effect::Raise(member) => format!("Raise<{}>", member.name(&defs.aliases)),
        Effect::Alloc(Some(i)) | Effect::Free(Some(i)) => format!("{name}<{}>", caller.brands[i]),
        _ => name.into(),
    }
}
