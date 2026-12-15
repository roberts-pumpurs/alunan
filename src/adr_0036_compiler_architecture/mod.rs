mod interpret;
mod lower;
mod resolve;

use crate::{
    data::*,
    diagnostic::{Error, Result},
    effects::Effect,
};

pub struct Program {
    signatures: Vec<Signature>,
    bodies: Vec<Body>,
}

pub fn compile(source: &str) -> Result<Program> {
    let resolve::Resolved {
        signatures,
        trees,
        defs,
    } = resolve::resolve(crate::syntax::parse(source)?)?;
    let bodies = trees
        .iter()
        .enumerate()
        .map(|(i, tree)| lower::lower(&defs, &signatures, i, tree))
        .collect::<Result<Vec<_>>>()?;
    if let Some(main) = signatures.iter().find(|f| f.name == "main")
        && let Some(&effect) = main.needs.iter().find(|e| matches!(e, Effect::User(_)))
    {
        return Err(Error::new(
            main.span.clone(),
            format!("main requires a handler for {}", defs.name(effect)),
        ));
    }
    crate::termination::check_calls(&bodies)?;
    for body in &bodies {
        crate::cleanup::check(body)?;
        crate::constraints::check(body)?;
    }
    Ok(Program { signatures, bodies })
}

#[cfg(test)]
mod tests;
