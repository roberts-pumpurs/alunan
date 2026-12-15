use crate::{
    data::{Errors, Success, Ty},
    diagnostic::{Error, Result},
    syntax::TypeName,
};
use std::collections::HashMap;

#[derive(Clone, Copy)]
enum Alias {
    Value(Ty),
    Errors(Errors),
}

#[derive(Default)]
pub struct Aliases(HashMap<String, Alias>);

impl Aliases {
    pub fn errors(&self, name: &str) -> Option<Errors> {
        match self.0.get(name) {
            Some(Alias::Errors(e)) => Some(*e),
            _ => Errors::member(name),
        }
    }

    pub fn ty(&self, t: &TypeName) -> Result<Ty> {
        if t.bound.is_some() {
            return Err(Error::new(
                t.span.clone(),
                "expected a read count refinement on the return type",
            ));
        }
        if t.args.is_empty()
            && let Some(Alias::Value(ty)) = self.0.get(&t.name)
        {
            return Ok(*ty);
        }
        match (t.name.as_str(), t.args.as_slice()) {
            ("&[]", [item]) if self.ty(item)? == Ty::U8 => Ok(Ty::Bytes),
            ("Unit", []) => Ok(Ty::Unit),
            ("Bool", []) => Ok(Ty::Bool),
            ("Bytes", []) => Ok(Ty::Bytes),
            ("u8", []) => Ok(Ty::U8),
            ("usize", []) => Ok(Ty::Usize),
            ("Result", [value, err]) => {
                let success = match self.ty(value)? {
                    Ty::Unit => Success::Unit,
                    Ty::Bool => Success::Bool,
                    Ty::Usize => Success::Usize,
                    _ => {
                        return Err(Error::new(
                            value.span.clone(),
                            "expected Bool, Unit or usize",
                        ));
                    }
                };
                Ok(Ty::Result(success, Errors::parse(err, self)?))
            }
            _ => Err(Error::new(
                t.span.clone(),
                format!("unsupported type `{}`", t.name),
            )),
        }
    }
}

fn ready(t: &TypeName, pending: &[(String, TypeName)]) -> bool {
    !pending.iter().any(|(name, _)| name == &t.name) && t.args.iter().all(|arg| ready(arg, pending))
}

pub fn resolve(mut pending: Vec<(String, TypeName)>) -> Result<Aliases> {
    let mut aliases = Aliases::default();
    while !pending.is_empty() {
        let Some(index) = pending.iter().position(|(_, t)| ready(t, &pending)) else {
            return Err(Error::new(pending[0].1.span.clone(), "cyclic type alias"));
        };
        let (name, t) = pending.remove(index);
        let alias = if t.name == "|" || aliases.errors(&t.name).is_some() {
            Alias::Errors(Errors::parse(&t, &aliases)?)
        } else {
            Alias::Value(aliases.ty(&t)?)
        };
        if matches!(
            name.as_str(),
            "Unit" | "Bool" | "u8" | "usize" | "Int" | "Result"
        ) || name == "Bytes" && !matches!(alias, Alias::Value(Ty::Bytes))
        {
            return Err(Error::new(t.span, format!("cannot redefine {name}")));
        }
        aliases.0.insert(name, alias);
    }
    Ok(aliases)
}
