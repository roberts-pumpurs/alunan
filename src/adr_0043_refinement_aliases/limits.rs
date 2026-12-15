//! Resolve names at the use site. Only argument positions, local slots
//! and constants enter the proof graph. Source names stay in diagnostics.
use super::Aliases;
use crate::{
    data::{LocalId, Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Bound, LimitExpr, TypeName},
};

pub(super) struct Definition {
    strict: bool,
    span: Span,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Limit<T> {
    Literal(usize),
    Slot(T),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Upper<T> {
    pub strict: bool,
    pub limit: Limit<T>,
}

impl Upper<usize> {
    pub fn bind(self, values: &[LocalId]) -> Upper<LocalId> {
        Upper {
            strict: self.strict,
            limit: match self.limit {
                Limit::Literal(n) => Limit::Literal(n),
                Limit::Slot(i) => Limit::Slot(values[i]),
            },
        }
    }
}

#[derive(Clone)]
pub struct Site {
    pub declaration: Span,
    pub definition: Option<Span>,
    pub requirement: String,
}

#[derive(Clone)]
pub struct Parameter {
    pub index: usize,
    pub bound: Upper<usize>,
    pub site: Site,
}

impl Aliases {
    pub fn declare_limit(
        &mut self,
        name: String,
        (param, ty): (String, String),
        body: TypeName,
        span: Span,
    ) -> Result<()> {
        if matches!(
            name.as_str(),
            "Unit" | "Bool" | "u8" | "usize" | "Int" | "Result" | "Bytes"
        ) {
            return Err(Error::new(span, format!("cannot redefine {name}")));
        }
        let Some(Bound::Compare {
            binder,
            variable,
            strict,
            limit: LimitExpr::Name(limit),
        }) = body.bound
        else {
            return Err(Error::new(
                body.span,
                "expected a usize comparison with the alias parameter",
            ));
        };
        if ty != "usize"
            || body.name != "usize"
            || binder != variable
            || param != limit
            || binder == param
        {
            return Err(Error::new(
                body.span,
                format!("expected a distinct usize binder compared with `{param}`"),
            ));
        }
        self.limits.insert(name, Definition { strict, span });
        Ok(())
    }

    pub fn upper<T>(
        &self,
        ty: &TypeName,
        value: &str,
        lookup: impl FnOnce(&str) -> Result<(T, Ty)>,
    ) -> Result<Option<(Upper<T>, Site)>> {
        let (strict, argument, definition) = match &ty.bound {
            Some(Bound::Apply(limit)) => {
                let def = self.limits.get(&ty.name).ok_or_else(|| {
                    Error::new(
                        ty.span.clone(),
                        format!("unknown value-parameterized alias `{}`", ty.name),
                    )
                })?;
                (def.strict, limit, Some(def.span.clone()))
            }
            Some(Bound::Compare {
                binder,
                variable,
                strict,
                limit,
            }) => {
                if binder != variable
                    || !(ty.name == "usize"
                        || matches!(
                            self.names.get(&ty.name),
                            Some(super::Alias::Value(Ty::Usize))
                        ))
                    || matches!(limit, LimitExpr::Name(n) | LimitExpr::Length(n, _) if n == binder)
                {
                    return Err(Error::new(
                        ty.span.clone(),
                        "expected a usize binder compared with an outer limit",
                    ));
                }
                (*strict, limit, None)
            }
            _ => return Ok(None),
        };
        let (limit, label) = match argument {
            LimitExpr::Literal(n) => (Limit::Literal(*n), n.to_string()),
            LimitExpr::Name(name) => {
                let (id, kind) = lookup(name)?;
                if kind != Ty::Usize {
                    return Err(Error::new(
                        ty.span.clone(),
                        format!("expected a usize limit, found `{name}`"),
                    ));
                }
                (Limit::Slot(id), name.clone())
            }
            LimitExpr::Length(name, method) => {
                let (id, kind) = lookup(name)?;
                if method != "len" || !matches!(kind, Ty::ByteArray | Ty::Bytes | Ty::Arguments) {
                    return Err(Error::new(
                        ty.span.clone(),
                        "only fixed view lengths can supply this limit",
                    ));
                }
                (Limit::Slot(id), format!("{name}.len()"))
            }
        };
        let op = if strict { "<" } else { "<=" };
        let mut requirement = format!("{value} {op} {label}");
        if definition.is_some() {
            requirement = format!("{}({label}) requires {requirement}", ty.name);
        }
        Ok(Some((
            Upper { strict, limit },
            Site {
                declaration: ty.span.clone(),
                definition,
                requirement,
            },
        )))
    }

    pub fn parameter_bound(
        &self,
        ty: &TypeName,
        value: &str,
        params: &[(String, Ty)],
    ) -> Result<Option<Parameter>> {
        let resolved = self.upper(ty, value, |name| {
            params
                .iter()
                .enumerate()
                .find(|(_, (n, _))| n == name)
                .map(|(i, (_, t))| (i, *t))
                .ok_or_else(|| {
                    Error::new(
                        ty.span.clone(),
                        format!("expected an earlier parameter named `{name}`"),
                    )
                })
        })?;
        Ok(resolved.map(|(bound, site)| Parameter {
            index: params.len(),
            bound,
            site,
        }))
    }

    pub fn result_bound(
        &self,
        result: &mut TypeName,
        params: &[(String, Ty)],
    ) -> Result<Option<(Upper<usize>, Site)>> {
        let value = match result.args.as_mut_slice() {
            [ok, _] if result.name == "Result" => ok,
            _ => result,
        };
        if let Some(Bound::Compare {
            binder, variable, ..
        }) = &value.bound
            && binder != variable
        {
            return Err(Error::new(
                value.span.clone(),
                "expected a read count bounded using its own binder",
            ));
        }
        let Some(contract) = self.parameter_bound(value, "result", params)? else {
            return Ok(None);
        };
        value.bound = None;
        value.name = "usize".into();
        Ok(Some((contract.bound, contract.site)))
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    const COUNTS: &str = include_str!("../../tests/programs/count-bounds.alu");

    #[test]
    fn refinement_aliases_use_the_limit_at_the_binding_and_at_each_call() {
        let saved = "type AtMost(limit: usize) = { n: usize | n <= limit };
            fn take(n: usize, k: AtMost(n)) -> AtMost(n) { k }
            fn useSaved() -> usize {
                let mut n = 8;
                let saved: AtMost(n) = 5;
                n = 3;
                take(8, saved)
            }";
        compile(saved).unwrap();
        for bad in [
            saved.replace("take(8", "take(n"),
            saved.replace("take(8", "take(3"),
            saved.replace("= 5;", "= 9;"),
            saved.replace("{ k }", "{ 1 }"),
        ] {
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains("required count bound"), "{error:?}");
        }
    }

    #[test]
    fn refinement_aliases_distinguish_error_from_a_zero_index() {
        compile(COUNTS).unwrap();
        for bad in [
            COUNTS.replace("Err(BoundsError)", "Ok(0)"),
            COUNTS.replace("8191)", "8192)"),
            COUNTS.replace("8191)", "n)"),
            COUNTS.replace("byteAt(bytes, i)", "byteAt(b\"\" , 0)"),
            COUNTS.replace("let rejected =", "discard b\"\"[0]; let rejected ="),
            COUNTS.replace(
                "Err(e: BoundsError) => true",
                "Err(e: BoundsError) => b\"\"[0] == b'x'",
            ),
        ] {
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains("cannot prove"), "{error:?}");
        }
    }

    #[test]
    fn refinement_aliases_reject_capture_unknown_inputs_and_effectful_types() {
        for (old, new, reason) in [
            ("n <= limit", "n <= n", "distinct usize binder"),
            ("limit: usize", "limit: Bool", "distinct usize binder"),
            (
                "bytes: Bytes, i: IndexBelow(bytes.len())",
                "i: IndexBelow(bytes.len()), bytes: Bytes",
                "earlier parameter",
            ),
            (
                "IndexBelow(bytes.len())",
                "IndexBelow(bytes)",
                "usize limit",
            ),
            (
                "IndexBelow(length)",
                "IndexBelow(length.len())",
                "fixed view lengths",
            ),
            (
                "AtMost(n) = n",
                "AtMost(Source.read(&mut dst)) = n",
                "expected",
            ),
            (
                "AtMost(dst.len())",
                "IndexBelow(dst.len())",
                "does not match",
            ),
        ] {
            let bad = COUNTS.replacen(old, new, 1);
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains(reason), "{error:?}");
        }
    }
}
