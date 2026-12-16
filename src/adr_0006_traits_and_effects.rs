use crate::{
    adr_0024_permission_aliases::Contract,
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

impl crate::syntax::Need {
    pub fn register(
        &self,
        defs: &mut Definitions,
        templates: &BTreeMap<String, Vec<(Signature, Contract)>>,
    ) -> Result<()> {
        Families::register(defs, &self.ty, templates).map_err(|error| match &self.alias {
            Some(site) => error.related(site.clone(), "effect alias declared here"),
            None => error,
        })
    }
}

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
        templates: &BTreeMap<String, Vec<(Signature, Contract)>>,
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
            op.from = from
                .resolve(&op, &defs.aliases)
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

pub struct Trait {
    pub name: String,
    pub methods: Vec<Signature>,
    pub implementations: Vec<Implementation>,
}

pub struct Implementation {
    pub record: crate::adr_0035_library_policies::Record,
    pub methods: Vec<usize>,
    pub span: Span,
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
    fn matcher_and_emit_only_specialize_the_pairs_used_by_the_source() {
        let src = include_str!("../tests/programs/matcher.alu").replace("visit(&b,", "visit(&a,");
        let p = compile(&src).unwrap();
        let names = p
            .signatures
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names.iter().filter(|&&n| n == "visit<Prefix>").count(), 1);
        assert!(names.contains(&"check<Prefix>"));
        assert!(!names.contains(&"check<Suffix>") && !names.contains(&"visit<Suffix>"));
        // Unused implementations still have to prove their array accesses.
        reject(
            &src.replace("line.len() > 0 && line[line.len()", "line[line.len()"),
            "byte index",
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

    #[test]
    fn matcher_and_emit_bind_the_method_to_the_type_and_the_request_to_the_handler() {
        let src = include_str!("../tests/programs/matcher.alu");
        let p = compile(src).unwrap();
        let ir = p.dump(src);
        for name in ["Prefix", "Suffix"] {
            assert!(
                ir.contains(&format!("call Matcher<{name}>.matches")),
                "{ir}"
            );
            assert!(ir.contains(&format!("call check<{name}>")), "{ir}");
        }
        assert!(ir.contains("request Emit<LineNumber>.emit via p0"));
        let wrong = src
            .replace("implements Emit<LineNumber>", "implements Emit<Bytes>")
            .replace("fn emit(value: LineNumber)", "fn emit(value: Bytes)")
            .replace("value.value", "value.len()");
        reject(&wrong, "requires Emit<LineNumber>");
        reject(
            &src.replace("visit(&a, b\"bin\"", "visit(a, b\"bin\""),
            "borrow the Matcher receiver",
        );
        reject(
            &src.replace("matcher.matches(line)", "matcher.extra(line)"),
            "Matcher has no method extra",
        );
        reject(
            &src.replace("matcher.matches(line)", "matcher.byte == b'a'"),
            "expected a struct field",
        );
        reject(
            &src.replace("impl Matcher for Suffix", "impl Matcher for Prefix"),
            "already implements Matcher",
        );
        reject(
            &src.replace(
                "impl Matcher for Suffix",
                "impl Matcher for Suffix {} impl Matcher for Suffix",
            ),
            "missing Matcher.matches",
        );
        reject(
            &src.replace(
                "impl Matcher for Suffix {\n    fn matches(&self, line: Bytes)",
                "impl Matcher for Suffix {\n    fn matches(&self, line: usize)",
            ),
            "does not match Matcher.matches",
        );
        reject(
            &src.replace("line.len() > 0 && line[0]", "line[0]"),
            "byte index",
        );
        reject(
            &src.replace("self.byte", "move self"),
            "cannot move a shared receiver",
        );
    }

    #[test]
    fn matcher_and_emit_check_unused_helpers_and_borrow_the_receiver_at_the_call() {
        let missing = include_str!("../tests/programs/matcher-missing.alu");
        let unused = missing.split("fn main").next().unwrap();
        compile(unused).unwrap();
        reject(
            &unused.replace("matcher.matches(line)", "matcher.matches(3)"),
            "expected Bytes",
        );
        reject(missing, "Offset does not implement Matcher");
        let src = include_str!("../tests/programs/matcher-view.alu");
        reject(
            &src.replace(
                "if check(&needle, line)",
                "input[0] = b'b'; if check(&needle, line)",
            ),
            "invalidate",
        );
        reject(
            &src.replace(
                "if check(&needle, line)",
                "let other = move needle; if check(&needle, line)",
            ),
            "moved struct",
        );
        reject(
            &src.replace(
                "check(&needle, line)",
                "check(&needle, -> Bytes { input[0] = b'b'; line })",
            ),
            "invalidate",
        );
    }
}
