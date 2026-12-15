use crate::{
    data::{Errors, Success, Ty},
    diagnostic::{Error, Result},
    syntax::{Bound, Function, TypeName},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum Alias {
    Value(Ty),
    Errors(Errors),
    Predicate(usize),
}

#[derive(Default)]
pub struct Aliases(BTreeMap<String, Alias>);

impl Aliases {
    pub fn errors(&self, name: &str) -> Option<Errors> {
        match self.0.get(name) {
            Some(Alias::Errors(e)) => Some(*e),
            _ => Errors::member(name),
        }
    }

    pub fn predicate(&self, t: &TypeName) -> Option<usize> {
        if t.args.is_empty()
            && t.bound.is_none()
            && let Some(Alias::Predicate(index)) = self.0.get(&t.name)
        {
            return Some(*index);
        }
        None
    }

    pub fn validate(&self, signatures: &[crate::data::Signature]) -> Result<()> {
        for alias in self.0.values() {
            if let Alias::Predicate(index) = alias {
                let f = &signatures[*index];
                if !matches!(f.params.as_slice(), [(_, Ty::Bytes)])
                    || f.result != Ty::Bool
                    || !f.needs.is_empty()
                    || !f.callbacks.is_empty()
                    || !f.predicates.is_empty()
                {
                    return Err(Error::new(
                        f.span.clone(),
                        "expected an effect-free predicate from Bytes to Bool",
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn result_type(&self, t: &TypeName, brands: &[String]) -> Result<Ty> {
        if t.name == "Never" && t.args.is_empty() && t.bound.is_none() {
            return Ok(Ty::Never);
        }
        if t.name == "Buffer" && t.bound.is_none() {
            return Ok(Ty::Buffer(crate::identity::brand(t, brands)?));
        }
        if t.name == "Result"
            && let [value, error] = t.args.as_slice()
            && value.name == "Buffer"
            && value.bound.is_none()
            && t.bound.is_none()
        {
            return Ok(Ty::Result(
                Success::Buffer(crate::identity::brand(value, brands)?),
                Errors::parse(error, self)?,
            ));
        }
        self.ty(t)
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
            ("&[]", [item]) if self.ty(item)? == Ty::Bytes => Ok(Ty::Arguments),
            ("Int", []) => Ok(Ty::Int),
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
                    Ty::U8 => Success::U8,
                    _ => {
                        return Err(Error::new(
                            value.span.clone(),
                            "expected Bool, Unit, u8 or usize",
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

fn dependency<'a>(t: &'a TypeName, pending: &BTreeMap<String, TypeName>) -> Option<&'a TypeName> {
    if pending.contains_key(&t.name) {
        Some(t)
    } else {
        t.args.iter().find_map(|arg| dependency(arg, pending))
    }
}

pub fn resolve(declarations: Vec<(String, TypeName)>, functions: &[Function]) -> Result<Aliases> {
    let mut aliases = Aliases::default();
    let mut pending = declarations.into_iter().collect::<BTreeMap<_, _>>();
    let mut path = Vec::new();
    let mut visiting = BTreeSet::new();
    while let Some((first, _)) = pending.first_key_value() {
        let name = path.pop().unwrap_or_else(|| first.clone());
        visiting.insert(name.clone());
        if let Some(dep) = dependency(&pending[&name], &pending) {
            if visiting.contains(&dep.name) {
                return Err(Error::new(
                    dep.span.clone(),
                    format!("cyclic type alias through {}", dep.name),
                ));
            }
            path.push(name);
            path.push(dep.name.clone());
            continue;
        }
        visiting.remove(&name);
        let mut t = pending.remove(&name).unwrap();
        let alias = if let Some(Bound::Predicate {
            binder,
            function,
            argument,
        }) = &t.bound
        {
            if binder != argument {
                return Err(Error::new(
                    t.span,
                    "predicate must refer to the refinement binder",
                ));
            }
            let index = functions
                .iter()
                .position(|f| f.header.name == *function)
                .ok_or_else(|| {
                    Error::new(t.span.clone(), format!("unknown predicate {function}"))
                })?;
            t.bound = None;
            if aliases.ty(&t)? != Ty::Bytes {
                return Err(Error::new(t.span, "expected a Bytes refinement"));
            }
            Alias::Predicate(index)
        } else if let Some(index) = aliases.predicate(&t) {
            Alias::Predicate(index)
        } else if t.name == "|" || aliases.errors(&t.name).is_some() {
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

#[cfg(test)]
mod tests {
    use crate::{allocation::System, compiler::compile};
    use std::io;

    #[test]
    fn aliases_apply_in_local_annotations_and_read_contracts() {
        let s = include_str!("../tests/programs/aliases.alu");
        let p = compile(s).unwrap();
        assert_eq!(
            p.command(
                &[b"test"],
                &mut io::empty(),
                &mut vec![],
                &mut vec![],
                &mut System
            ),
            Some(0)
        );
        let bad = s.replace("ok: Accepted", "ok: Count");
        assert!(
            compile(&bad)
                .err()
                .unwrap()
                .message
                .contains("expected usize")
        );
        let cycle = "type First = Second; type Second = Third; type Third = Second;";
        let error = compile(cycle).err().unwrap();
        assert_eq!(error.span.start, cycle.rfind("Second").unwrap());
    }
}
