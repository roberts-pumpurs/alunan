use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
    syntax::TypeName,
};

pub fn brand(t: &TypeName, names: &[String]) -> Result<usize> {
    if let [arg] = t.args.as_slice()
        && arg.args.is_empty()
        && arg.bound.is_none()
        && let Some(index) = names.iter().position(|n| n == &arg.name)
    {
        return Ok(index);
    }
    Err(Error::new(
        t.span.clone(),
        format!("{} requires one declared allocator identity", t.name),
    ))
}

pub fn parameter(ty: Ty) -> Option<usize> {
    match ty {
        Ty::Buffer(i) | Ty::Allocator(i) => Some(i),
        _ => None,
    }
}

// A callee's identity parameters are local to its signature. Infer each
// substitution from the actual buffer and allocator arguments.
pub fn instantiate(
    callee: &Signature,
    caller: &Signature,
    args: &[(Ty, &Span)],
) -> Result<Vec<Effect>> {
    let mut bindings = vec![None; callee.brands.len()];
    for ((_, formal), &(actual, span)) in callee.captures.iter().chain(&callee.params).zip(args) {
        let Some(index) = parameter(*formal) else {
            continue;
        };
        let brand = parameter(actual).expect("checked resource argument");
        if let Some((previous, first)) = bindings[index].clone()
            && previous != brand
        {
            return Err(Error::new(
                span.clone(),
                format!(
                    "allocator identity mismatch in {}: expected {}, found {}",
                    callee.name, caller.brands[previous], caller.brands[brand]
                ),
            )
            .related(first, "identity fixed by this argument"));
        }
        bindings[index] = Some((brand, span.clone()));
    }
    Ok(callee
        .needs
        .iter()
        .map(|&effect| match effect {
            Effect::Alloc(Some(i)) => Effect::Alloc(Some(bindings[i].as_ref().unwrap().0)),
            Effect::Free(Some(i)) => Effect::Free(Some(bindings[i].as_ref().unwrap().0)),
            _ => effect,
        })
        .collect())
}
