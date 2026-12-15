mod interpret;
mod lower;
pub(crate) mod parse;

use crate::{data::*, diagnostic::Result};

pub struct Program {
    signatures: Vec<Signature>,
    bodies: Vec<Body>,
}

pub fn compile(source: &str) -> Result<Program> {
    let (signatures, trees) = parse::parse(source)?;
    let bodies = trees
        .iter()
        .enumerate()
        .map(|(i, tree)| lower::lower(&signatures, i, tree))
        .collect::<Result<Vec<_>>>()?;
    crate::termination::check_calls(&bodies)?;
    for body in &bodies {
        crate::constraints::check(body)?;
    }
    Ok(Program { signatures, bodies })
}

#[cfg(test)]
mod tests;
