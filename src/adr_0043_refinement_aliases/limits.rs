//! Resolve names at the use site. Only argument positions, local slots
//! and constants enter the proof graph. Source names stay in diagnostics.
use super::Aliases;
use crate::{
    adr_0042_reusable_indices::{Conditions, Limit, reverse},
    data::{Binary, Span, Ty},
    diagnostic::{Error, Result},
    syntax::{Bound, LimitExpr, TypeName},
};

pub(super) struct Definition {
    arity: usize,
    conditions: Conditions<usize>,
    span: Span,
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
    pub bound: Conditions<usize>,
    pub site: Site,
}

pub fn base(ty: &TypeName) -> Ty {
    if matches!(ty.name.as_str(), "Bytes" | "&mut [u8]") {
        Ty::Bytes
    } else {
        Ty::Usize
    }
}

fn describe(options: Vec<String>) -> String {
    if options.len() == 1 {
        options.into_iter().next().unwrap()
    } else {
        format!("({})", options.join(" || "))
    }
}

fn alternatives<'a>(
    tests: &'a [(LimitExpr, Binary, LimitExpr)],
    binder: &str,
    ty: Ty,
    span: &Span,
) -> Result<Vec<(Binary, &'a LimitExpr)>> {
    let subject = |arg: &LimitExpr| match arg {
        LimitExpr::Name(n) => ty == Ty::Usize && n == binder,
        LimitExpr::Length(n, method) => ty == Ty::Bytes && n == binder && method == "len",
        _ => false,
    };
    tests
        .iter()
        .map(|(left, op, right)| {
            let (op, other) = if subject(left) {
                (*op, right)
            } else if subject(right) {
                (reverse(*op), left)
            } else {
                let requirement = if ty == Ty::Bytes {
                    format!("expected a comparison with {binder}.len()")
                } else {
                    format!("expected a read count bounded using its binder `{binder}`")
                };
                return Err(Error::new(span.clone(), requirement));
            };
            if matches!(other, LimitExpr::Name(n) | LimitExpr::Length(n, _) if n == binder) {
                return Err(Error::new(
                    span.clone(),
                    "expected a distinct usize binder and outer limit",
                ));
            }
            Ok((op, other))
        })
        .collect()
}

impl Aliases {
    fn argument<T>(
        &self,
        arg: &LimitExpr,
        span: &Span,
        lookup: &impl Fn(&str) -> Result<(T, Ty)>,
    ) -> Result<(Limit<T>, String)> {
        match arg {
            LimitExpr::Call(name, args) => {
                let Some(&function) = self.functions.get(name) else {
                    return Err(Error::new(
                        span.clone(),
                        format!("unknown numeric helper `{name}`"),
                    ));
                };
                let mut values = Vec::new();
                let mut labels = Vec::new();
                for a in args {
                    let (value, label) = self.argument(a, span, lookup)?;
                    values.push(value);
                    labels.push(label);
                }
                Ok((
                    Limit::Call(function, values),
                    format!("{name}({})", labels.join(", ")),
                ))
            }
            LimitExpr::Literal(n) => Ok((Limit::Literal(*n), n.to_string())),
            LimitExpr::Name(name) => {
                let (id, kind) = lookup(name)?;
                if kind != Ty::Usize {
                    return Err(Error::new(
                        span.clone(),
                        format!("expected a usize limit, found `{name}`"),
                    ));
                }
                Ok((Limit::Slot(id), name.clone()))
            }
            LimitExpr::Length(name, method) => {
                let (id, kind) = lookup(name)?;
                if method != "len"
                    || !matches!(
                        kind,
                        Ty::ByteArray | Ty::Text | Ty::Bytes | Ty::Arguments | Ty::TextParts
                    )
                {
                    return Err(Error::new(
                        span.clone(),
                        "only fixed view lengths can supply this limit",
                    ));
                }
                Ok((Limit::Slot(id), format!("{name}.len()")))
            }
        }
    }

    pub fn declare_limit(
        &mut self,
        name: String,
        parameters: Vec<(String, String)>,
        body: TypeName,
        span: Span,
    ) -> Result<()> {
        if matches!(
            name.as_str(),
            "Unit" | "Bool" | "u8" | "usize" | "Int" | "Result" | "Bytes"
        ) {
            return Err(Error::new(span, format!("cannot redefine {name}")));
        }
        let Some(Bound::Compare { binder, tests }) = body.bound else {
            return Err(Error::new(body.span, "expected a usize refinement"));
        };
        if body.name != "usize"
            || parameters.iter().enumerate().any(|(i, (name, ty))| {
                ty != "usize" || name == &binder || parameters[..i].iter().any(|(n, _)| n == name)
            })
        {
            return Err(Error::new(
                body.span,
                "expected a distinct usize binder and unique usize parameters",
            ));
        }
        let mut conditions = Vec::new();
        for clause in &tests {
            let mut options = vec![];
            for (op, arg) in alternatives(clause, &binder, Ty::Usize, &body.span)? {
                let (limit, _) = self.argument(arg, &body.span, &|n| {
                    parameters
                        .iter()
                        .position(|(p, _)| n == p)
                        .map(|i| (i, Ty::Usize))
                        .ok_or_else(|| {
                            Error::new(body.span.clone(), format!("unknown alias parameter `{n}`"))
                        })
                })?;
                options.push((op, limit));
            }
            conditions.push(options);
        }
        self.limits.insert(
            name,
            Definition {
                arity: parameters.len(),
                conditions: Conditions {
                    clauses: conditions,
                },
                span,
            },
        );
        Ok(())
    }

    pub fn conditions<T: Copy>(
        &self,
        ty: &TypeName,
        value: &str,
        lookup: impl Fn(&str) -> Result<(T, Ty)>,
    ) -> Result<Option<(Conditions<T>, Site)>> {
        let mut definition = None;
        let mut prefix = String::new();
        let mut terms = Vec::new();
        let bound = match &ty.bound {
            Some(Bound::Compare { binder, tests }) => {
                let subject = match ty.name.as_str() {
                    "Bytes" | "&mut [u8]" => format!("{value}.len()"),
                    "usize" => value.to_owned(),
                    _ if matches!(
                        self.names.get(&ty.name),
                        Some(super::Alias::Value(Ty::Usize))
                    ) =>
                    {
                        value.to_owned()
                    }
                    _ => {
                        return Err(Error::new(
                            ty.span.clone(),
                            "expected a usize or Bytes refinement",
                        ));
                    }
                };
                let mut constraints = Vec::new();
                for clause in tests {
                    let mut options = vec![];
                    let mut labels = vec![];
                    for (op, arg) in alternatives(clause, binder, base(ty), &ty.span)? {
                        let (limit, label) = self.argument(arg, &ty.span, &lookup)?;
                        labels.push(format!("{subject} {} {label}", op.symbol()));
                        options.push((op, limit));
                    }
                    terms.push(describe(labels));
                    constraints.push(options);
                }
                Conditions {
                    clauses: constraints,
                }
            }
            Some(Bound::Apply(_)) | None if ty.args.is_empty() => {
                let args: &[_] = match &ty.bound {
                    Some(Bound::Apply(args)) => args,
                    _ => &[],
                };
                let Some(def) = self.limits.get(&ty.name) else {
                    if args.is_empty() {
                        return Ok(None);
                    }
                    return Err(Error::new(
                        ty.span.clone(),
                        format!("unknown value-parameterized alias `{}`", ty.name),
                    ));
                };
                if args.len() != def.arity {
                    return Err(Error::new(
                        ty.span.clone(),
                        format!("{} requires {} value arguments", ty.name, def.arity),
                    ));
                }
                let mut arguments = vec![];
                let mut labels = vec![];
                for arg in args {
                    let (limit, label) = self.argument(arg, &ty.span, &lookup)?;
                    arguments.push(limit);
                    labels.push(label);
                }
                for clause in &def.conditions.clauses {
                    let mut options = vec![];
                    for (op, limit) in clause {
                        let label = match limit {
                            Limit::Literal(n) => n.to_string(),
                            Limit::Slot(i) => labels[*i].clone(),
                            Limit::Call(..) => unreachable!(
                                "alias definitions only compare parameters and literals"
                            ),
                        };
                        options.push(format!("{value} {} {label}", op.symbol()));
                    }
                    terms.push(describe(options));
                }
                let suffix = if labels.is_empty() {
                    String::new()
                } else {
                    format!("({})", labels.join(", "))
                };
                prefix = format!("{}{suffix} requires ", ty.name);
                definition = Some(def.span.clone());
                for (i, arg) in arguments.iter().enumerate() {
                    if matches!(arg, Limit::Call(..))
                        && !def
                            .conditions
                            .clauses
                            .iter()
                            .flatten()
                            .any(|(_, l)| *l == Limit::Slot(i))
                    {
                        return Err(Error::new(
                            ty.span.clone(),
                            "a helper call must supply a used alias parameter",
                        ));
                    }
                }
                def.conditions.substitute(|i| arguments[i].clone())
            }
            _ => return Ok(None),
        };
        Ok(Some((
            bound,
            Site {
                declaration: ty.span.clone(),
                definition,
                requirement: prefix + &terms.join(" && "),
            },
        )))
    }

    pub fn parameter_bound(
        &self,
        ty: &TypeName,
        value: &str,
        params: &[(String, Ty)],
    ) -> Result<Option<Parameter>> {
        let resolved = self.conditions(ty, value, |name| {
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
    ) -> Result<Option<(Conditions<usize>, Site)>> {
        let value = match result.args.as_mut_slice() {
            [ok, _] if result.name == "Result" => ok,
            _ => result,
        };
        let Some(contract) = self.parameter_bound(value, "result", params)? else {
            return Ok(None);
        };
        value.bound = None;
        if base(value) == Ty::Usize {
            value.name = "usize".into();
        }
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
