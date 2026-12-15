use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::Effect,
    syntax::{Function, Stmt, TypeName},
};

pub(super) fn binding(name: &str, span: &Span) -> Result<()> {
    if matches!(name, "Ok" | "Output") {
        return Err(Error::new(span.clone(), format!("reserved name `{name}`")));
    }
    Ok(())
}

fn ty(t: &TypeName) -> Result<Ty> {
    match (t.name.as_str(), t.args.as_slice()) {
        ("Unit", []) => Ok(Ty::Unit),
        ("Bool", []) => Ok(Ty::Bool),
        ("Bytes", []) => Ok(Ty::Bytes),
        ("u8", []) => Ok(Ty::U8),
        ("usize", []) => Ok(Ty::Usize),
        ("Result", [value, err]) if err.name == "WriteError" && err.args.is_empty() => {
            match ty(value)? {
                Ty::Unit => Ok(Ty::WriteResult),
                Ty::Bool => Ok(Ty::ReportResult),
                _ => Err(Error::new(value.span.clone(), "expected Bool or Unit")),
            }
        }
        _ => Err(Error::new(
            t.span.clone(),
            format!("unsupported type `{}`", t.name),
        )),
    }
}

pub fn signatures(functions: Vec<Function>) -> Result<(Vec<Signature>, Vec<Vec<Stmt>>)> {
    let mut signatures: Vec<Signature> = Vec::new();
    let mut bodies = Vec::new();
    for f in functions {
        binding(&f.name, &f.span)?;
        if let Some(previous) = signatures.iter().find(|s| s.name == f.name) {
            return Err(Error::new(f.span, "duplicate function")
                .related(previous.span.clone(), "first declaration"));
        }
        let mut params = Vec::new();
        for (name, t) in f.params {
            binding(&name, &f.span)?;
            if params.iter().any(|(n, _)| *n == name) {
                return Err(Error::new(f.span, "duplicate parameter"));
            }
            params.push((name, ty(&t)?));
        }
        let mut needs = Vec::new();
        for t in f.needs {
            let effect = match (t.name.as_str(), t.args.as_slice()) {
                ("Output", []) => Effect::Output,
                ("Alloc", []) => Effect::Alloc,
                _ => {
                    return Err(Error::new(
                        t.span,
                        format!("unsupported effect `{}`", t.name),
                    ));
                }
            };
            if needs.contains(&effect) {
                return Err(Error::new(t.span, "duplicate effect"));
            }
            needs.push(effect);
        }
        signatures.push(Signature {
            name: f.name,
            params,
            result: ty(&f.result)?,
            needs,
            span: f.span,
        });
        bodies.push(f.body);
    }
    Ok((signatures, bodies))
}
