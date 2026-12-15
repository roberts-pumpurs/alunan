use crate::{
    data::{Signature, Span},
    diagnostic::{Error, Result},
    effects::Effect,
};

pub fn require(caller: &Signature, effects: &[Effect], site: Span, operation: &str) -> Result<()> {
    for effect in effects {
        if !caller.needs.contains(effect) {
            return Err(
                Error::new(site, format!("{operation} requires {effect:?}")).related(
                    caller.span.clone(),
                    format!("{} does not declare {effect:?}", caller.name),
                ),
            );
        }
    }
    Ok(())
}
