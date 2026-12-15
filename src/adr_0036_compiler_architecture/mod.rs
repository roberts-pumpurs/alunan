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
    let mut bodies = trees
        .iter()
        .enumerate()
        .map(|(i, tree)| lower::lower(&defs, &signatures, i, tree))
        .collect::<Result<Vec<_>>>()?;
    let main = signatures.iter().find(|f| f.name == "main");
    if let Some(main) = main.or_else(|| signatures.iter().find(|f| f.name == "report"))
        && !main.predicates.is_empty()
    {
        return Err(Error::new(
            main.span.clone(),
            "host arguments must be validated by the entry point",
        ));
    }
    if let Some(main) = main
        && let Some(&effect) = main.needs.iter().find(|e| matches!(e, Effect::User(_)))
    {
        return Err(Error::new(
            main.span.clone(),
            format!("main requires a handler for {}", defs.name(effect)),
        ));
    }
    crate::termination::check_calls(&bodies)?;
    for (sig, body) in signatures.iter().zip(&mut bodies) {
        crate::refinements::check(sig, body, &signatures)?;
        crate::moves::check(body)?;
        crate::cleanup::check(body)?;
        crate::adr_0060_loan_analysis::check(body)?;
        crate::constraints::check(body)?;
        for block in body.blocks.values_mut() {
            block.instructions.retain(|i| {
                !matches!(
                    i.op,
                    Op::CheckPredicate(..)
                        | Op::CheckRead(..)
                        | Op::CheckLive(_)
                        | Op::ForgetCounter
                )
            });
        }
    }
    Ok(Program { signatures, bodies })
}

#[cfg(test)]
mod tests;
