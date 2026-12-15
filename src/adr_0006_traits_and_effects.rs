use crate::{
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::{Definitions, Effect, Service},
    syntax::TypeName,
};
use std::collections::BTreeMap;

/// Interface identities use resolved types so aliases share a handler.
/// Only concrete interfaces reach the interpreter and native backend.
#[derive(Default)]
pub struct Families(BTreeMap<String, Vec<(Ty, usize)>>);

impl Families {
    pub fn declare(&mut self, name: &str) {
        self.0.insert(name.into(), Vec::new());
    }

    pub fn contains(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    fn argument(defs: &Definitions, t: &TypeName) -> Result<Ty> {
        if let [argument] = t.args.as_slice()
            && t.bound.is_none()
        {
            return defs.aliases.ty(argument);
        }
        Err(Error::new(
            t.span.clone(),
            format!("{} requires one type argument", t.name),
        ))
    }

    pub fn register(
        defs: &mut Definitions,
        t: &TypeName,
        templates: &BTreeMap<String, Vec<(Signature, Vec<String>)>>,
    ) -> Result<()> {
        let Some(template) = templates.get(&t.name) else {
            return Ok(());
        };
        let ty = Self::argument(defs, t)?;
        let entries = defs.families.0.get_mut(&t.name).unwrap();
        if entries.iter().any(|&(other, _)| other == ty) {
            return Ok(());
        }
        let mut operations = vec![];
        for (op, from) in template {
            let mut op = op.clone();
            for (_, kind) in &mut op.params {
                if *kind == Ty::Variable {
                    *kind = ty;
                }
            }
            if op.result == Ty::Variable {
                op.result = ty;
            }
            op.from = crate::adr_0024_permission_aliases::resolve(
                &op.params, &op.owners, op.result, from, &op.span,
            )
            .map_err(|e| e.related(t.span.clone(), "effect used here"))?;
            if op.can_raise() {
                op.outcome()?;
            }
            operations.push(op);
        }
        entries.push((ty, defs.services.len()));
        defs.services.push(Service {
            callback: false,
            name: format!("{}<{}>", t.name, ty.name(&defs.aliases)),
            operations,
        });
        Ok(())
    }

    pub fn applied(defs: &Definitions, t: &TypeName) -> Result<Effect> {
        let Some(entries) = defs.families.0.get(&t.name) else {
            return Err(Error::new(
                t.span.clone(),
                format!("expected a parameterized effect, found {}", t.name),
            ));
        };
        let ty = Self::argument(defs, t)?;
        entries
            .iter()
            .find(|(kind, _)| *kind == ty)
            .map(|&(_, id)| Effect::User(id))
            .ok_or_else(|| {
                Error::new(
                    t.span.clone(),
                    format!(
                        "{}<{}> requires a matching handler or needs declaration",
                        t.name,
                        ty.name(&defs.aliases)
                    ),
                )
            })
    }

    pub fn visible(
        &self,
        name: &str,
        site: &Span,
        active: &[(Effect, usize)],
        needs: &[Effect],
    ) -> Result<Effect> {
        let mut choices = self.0[name]
            .iter()
            .map(|&(_, id)| Effect::User(id))
            .filter(|e| needs.contains(e) || active.iter().any(|(provided, _)| provided == e));
        match (choices.next(), choices.next()) {
            (Some(effect), None) => Ok(effect),
            (None, _) => Err(Error::new(
                site.clone(),
                format!("declare {name}<T> in needs or install a handler for it"),
            )),
            _ => Err(Error::new(
                site.clone(),
                format!("several {name} types are in scope, name the type in {name}<T>"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    fn reject(src: &str, reason: &str) {
        let err = compile(src)
            .err()
            .unwrap_or_else(|| panic!("accepted {src}"));
        assert!(
            err.message.contains(reason),
            "{err:?} expected {reason}\n{src}"
        );
    }

    #[test]
    fn matcher_and_emit_distinguish_instances_and_canonicalize_aliases() {
        let src = include_str!("../tests/programs/emit.alu");
        let p = compile(src).unwrap();
        let names = p
            .interfaces
            .iter()
            .filter(|s| !s.callback)
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, ["Emit<usize>", "Emit<Bytes>"]);
        reject(
            &src.replace("Emit<usize>.emit(2)", "Emit.emit(2)"),
            "several Emit types",
        );
        reject(
            &src.replace("Emit<usize>.emit(2)", "Emit<Bytes>.emit(2)"),
            "expected Bytes, found usize",
        );
        reject(
            &src.replace("Emit<usize>.emit(2)", "Emit<Bool>.emit(true)"),
            "Emit<Bool> requires",
        );
        reject(
            &src.replace("Emit<Bytes>, Emit<Count>", "Emit<usize>, Emit<Count>"),
            "duplicate effect",
        );
        reject(
            &src.replace("implements Emit<Bytes>", "implements Emit<usize>"),
            "does not match Emit<usize>.emit",
        );
        reject(
            &src.replace("needs Emit<Count>", "needs Emit"),
            "requires one type argument",
        );
        reject(
            &src.replace("needs Emit<Count>", "needs Emit<usize, Bytes>"),
            "requires one type argument",
        );
        reject(
            &src.replace("needs Emit<Count>", "needs Emit<Missing>"),
            "unsupported type",
        );
        reject(&src.replace("needs Emit<Count>", ""), "declare Emit<T>");
        reject(
            "effect Emit<T> { fn emit(value: Missing) -> T; }",
            "unsupported type",
        );
    }

    #[test]
    fn matcher_and_emit_recompute_loan_sources_for_each_instance() {
        let src = include_str!("../tests/programs/echo-text.alu");
        let explicit = src.replace("Echo.echo(value)", "Echo<&str>.echo(value)");
        compile(&explicit).unwrap();
        let stale = src.replace(
            "Stdout.line(bytes(saved))?;\n        data[0] = b'b';",
            "data[0] = b'b'; Stdout.line(bytes(saved))?;",
        );
        reject(&stale, "invalidate borrowed bytes");
        reject(
            "effect Pick<T> { fn get(a:T,b:T) -> T; }
                fn pick(a:&str,b:&str) -> &str from a needs Pick<&str> { Pick.get(a,b) }",
            "name the borrowed result",
        );
        compile(
            "effect Pick<T> { fn get(a:T,b:T) -> T; }
                fn pick(a:usize,b:usize) -> usize needs Pick<usize> { Pick.get(a,b) }",
        )
        .unwrap();
    }
}
