use crate::{
    adr_0024_permission_aliases::Contract,
    adr_0035_library_policies::{Record, constants::Parameter},
    data::{Signature, Span, Ty},
    diagnostic::{Error, Result},
    effects::{Definitions, Effect, Service},
    syntax::{Generic, TypeName},
};
use std::collections::BTreeMap;

/// Interface identities use resolved types so aliases share a handler.
/// Only concrete interfaces reach the interpreter and native backend.
#[derive(Default)]
pub struct Families(BTreeMap<String, Family>);

struct Family {
    policy: Option<Parameter>,
    entries: Vec<(Ty, usize)>,
}

impl crate::syntax::Need {
    pub fn register(
        &self,
        defs: &mut Definitions,
        generics: &[Generic],
        templates: &BTreeMap<String, Vec<(Signature, Contract)>>,
    ) -> Result<()> {
        let policy = generics
            .iter()
            .find(|g| {
                g.bound
                    .as_ref()
                    .is_some_and(|(b, _)| defs.constants.contains(b))
            })
            .and_then(Generic::policy);
        Families::register(defs, &self.ty, templates, policy.as_ref()).map_err(|error| match &self
            .alias
        {
            Some(site) => error.related(site.clone(), "effect alias declared here"),
            None => error,
        })
    }
}

impl Families {
    pub fn declare(&mut self, name: &str, generic: &Generic) {
        self.0.insert(
            name.into(),
            Family {
                policy: generic.policy(),
                entries: Vec::new(),
            },
        );
    }

    pub fn instance(&self, name: &str, ty: Ty) -> Option<usize> {
        self.0
            .get(name)?
            .entries
            .iter()
            .find(|(t, _)| *t == ty)
            .map(|p| p.1)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    pub fn argument(defs: &Definitions, t: &TypeName, policy: Option<&Parameter>) -> Result<Ty> {
        if let [argument] = t.args.as_slice()
            && t.bound.is_none()
        {
            if let Some(expected) = &defs.families.0[&t.name].policy {
                if !argument.args.is_empty() || argument.bound.is_some() {
                    return Err(Error::new(
                        argument.span.clone(),
                        format!("expected a policy implementing {}", expected.contract),
                    ));
                }
                let actual = defs.constants.instantiate(
                    &defs.aliases,
                    expected,
                    policy,
                    &(argument.name.clone(), argument.span.clone()),
                )?;
                return Ok(actual.map_or(Ty::Variable, Ty::Record));
            }
            if let Some(p) = policy
                && argument.name == p.name
                && argument.args.is_empty()
                && argument.bound.is_none()
            {
                return Ok(p.record.map_or(Ty::Variable, Ty::Record));
            }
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
        policy: Option<&Parameter>,
    ) -> Result<()> {
        let Some(template) = templates.get(&t.name) else {
            return Ok(());
        };
        let ty = Self::argument(defs, t, policy)?;
        let entries = &mut defs.families.0.get_mut(&t.name).unwrap().entries;
        if entries.iter().any(|&(other, _)| other == ty) {
            return Ok(());
        }
        let mut operations = vec![];
        for (op, from) in template {
            if ty == Ty::Variable
                && (op.result == Ty::Variable
                    || op.params.iter().any(|(_, kind)| *kind == Ty::Variable))
            {
                return Err(Error::new(
                    t.span.clone(),
                    "a policy can select a handler but cannot supply an operation value type",
                )
                .related(
                    op.span.clone(),
                    "operation uses its type argument as a value",
                ));
            }
            let mut op = op.clone();
            if let Ty::Record(record) = ty {
                op.specialize_checks(record);
            }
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

    // A helper has at most one policy parameter. All forwarding calls
    // have already checked its bound. Only concrete instantiations need
    // a provider for a particular nominal record.
    pub fn specialize(defs: &mut Definitions, needs: &mut Vec<Effect>, record: Record) {
        let ty = Ty::Record(record);
        for effect in needs.iter_mut() {
            let Effect::User(id) = *effect else { continue };
            let Some((name, family)) = defs
                .families
                .0
                .iter_mut()
                .find(|(_, family)| family.entries.contains(&(Ty::Variable, id)))
            else {
                continue;
            };
            let entries = &mut family.entries;
            let concrete = if let Some((_, index)) = entries.iter().find(|(t, _)| *t == ty) {
                *index
            } else {
                let index = defs.services.len();
                let mut operations = defs.services[id].operations.clone();
                for op in &mut operations {
                    op.specialize_checks(record);
                }
                defs.services.push(Service {
                    callback: false,
                    name: format!("{name}<{}>", ty.name(&defs.aliases)),
                    operations,
                });
                entries.push((ty, index));
                index
            };
            *effect = Effect::User(concrete);
        }
        // Publish<T> and Publish<Metrics> coincide for T = Metrics.
        let mut unique = Vec::new();
        for effect in needs.drain(..) {
            if !unique.contains(&effect) {
                unique.push(effect);
            }
        }
        *needs = unique;
    }

    pub fn symbolic(&self, id: usize) -> Option<&str> {
        self.0
            .iter()
            .find(|(_, family)| family.entries.contains(&(Ty::Variable, id)))
            .map(|(name, _)| name.as_str())
    }

    pub fn applied(defs: &Definitions, t: &TypeName, policy: Option<&Parameter>) -> Result<Effect> {
        if !defs.families.contains(&t.name) {
            return Err(Error::new(
                t.span.clone(),
                format!("expected a parameterized effect, found {}", t.name),
            ));
        };
        let ty = Self::argument(defs, t, policy)?;
        defs.families
            .instance(&t.name, ty)
            .map(Effect::User)
            .ok_or_else(|| {
                Error::new(
                    t.span.clone(),
                    format!(
                        "{}<{}> requires a matching handler or needs declaration",
                        t.name,
                        if ty == Ty::Variable {
                            t.args[0].name.clone()
                        } else {
                            ty.name(&defs.aliases)
                        }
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
            .entries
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

/// Method requirements use positions in the trait declaration. Generic
/// helpers map each receiver argument to their own effect variables.
#[derive(Clone, Default)]
pub struct ReceiverEffects {
    // Caller spellings are for diagnostics. Definition identity uses slots.
    pub variables: Vec<String>,
    pub bindings: BTreeMap<usize, Vec<usize>>,
    pub required: std::collections::BTreeSet<usize>,
}
impl ReceiverEffects {
    pub fn extend(
        &self,
        arguments: &[usize],
        implementation: &Implementation,
        needs: &mut Vec<Effect>,
    ) {
        for (slot, set) in implementation.effects.iter().enumerate() {
            if self.required.contains(&arguments[slot]) {
                for &e in set {
                    if !needs.contains(&e) {
                        needs.push(e);
                    }
                }
            }
        }
    }
}

pub struct Trait {
    pub span: Span,
    pub parameters: Vec<String>,
    pub name: String,
    pub methods: Vec<Signature>,
    pub implementations: Vec<Implementation>,
}
impl Trait {
    pub fn selected(&self, record: Record) -> &Implementation {
        self.implementations
            .iter()
            .find(|i| i.record.id == record.id)
            .expect("checked receiver")
    }
}

pub struct Implementation {
    pub effects: Vec<Vec<Effect>>,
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
    fn policy_operation_checks_the_bound_on_handlers_aliases_and_calls() {
        let src = include_str!("../tests/programs/policy-operation.alu");
        reject(
            include_str!("../tests/programs/policy-operation-wrong.alu"),
            "Log does not match Publish<Logs>.send",
        );
        for (old, new, expected) in [
            (
                "b\"metrics\"",
                "b\"audit\"",
                "allowed<Metrics> rejects this byte literal",
            ),
            (
                "if allowed<P>(raw)",
                "if allowed<Metrics>(raw)",
                "cannot prove allowed",
            ),
            (
                "Topic<App>",
                "Bytes",
                "does not match Publish<Metrics>.send",
            ),
            (
                "Topic<Metrics> needs",
                "Topic<Audit> needs",
                "does not match Publish<Metrics>.send",
            ),
            (
                "effects Posting",
                "struct Wrong { raw: Bytes } effects Bad = Publish<Wrong>; effects Posting",
                "Wrong does not implement TopicPolicy",
            ),
            (
                "effects Posting",
                "trait Other {const prefix: Bytes} fn wrong<P: Other>() -> Unit needs Publish<P> {} effects Posting",
                "expected TopicPolicy, found Other",
            ),
            (
                "effect Publish<S: TopicPolicy>",
                "effect Publish<S: Other>",
                "unknown constant trait `Other`",
            ),
            (
                "fn main",
                r#"fn unused() -> Unit needs Publish<Audit> { discard Publish<Audit>.send(b"m"); } fn main"#,
                "allowed<Audit> rejects this byte literal",
            ),
        ] {
            reject(&src.replace(old, new), expected);
        }
    }

    #[test]
    fn policy_effect_requires_the_declared_policy_through_forwarding() {
        let src = include_str!("../tests/programs/policy-effect.alu");
        reject(
            include_str!("../tests/programs/policy-effect-wrong.alu"),
            "log<Logs> requires Publish<Logs>",
        );
        for (old, new, expected) in [
            (
                "Posting<App>, Publish<Audit>",
                "Posting<App>",
                "relay<Audit> requires Publish<Audit>",
            ),
            (
                "needs Posting<S>",
                "needs Posting<App>",
                "send requires Publish<S>",
            ),
            (
                "Publish<T>.send",
                "Publish<Audit>.send",
                "requires Publish<Audit>",
            ),
            (
                "fn both",
                "fn unused<P: TopicPolicy>(msg: Bytes) -> Unit { send<P>(msg); } fn both",
                "send requires Publish<P>",
            ),
            (
                "fn both",
                "effect Emit<P> { fn emit(value: P) -> Unit; } fn unused<P: TopicPolicy>() -> Unit needs Emit<P> {} fn both",
                "cannot supply an operation value type",
            ),
            (
                "fn both",
                r#"struct Extra implements TopicPolicy { const prefix: Bytes = b"" const label: Bytes = b"" } fn unused() -> Unit { send<Extra>(b""); } fn both"#,
                "send<Extra> requires Publish<Extra>",
            ),
        ] {
            reject(&src.replace(old, new), expected);
        }
    }

    #[test]
    fn policy_effect_merges_overlapping_permissions_after_specialization() {
        let src = include_str!("../tests/programs/policy-effect.alu")
            .replace("needs Posting<S>", "needs Publish<Metrics>, Posting<S>")
            .replace("Publish<T>.send", "Publish.send");
        let p = compile(&src).unwrap();
        let relay = |name| {
            p.signatures
                .iter()
                .find(|s| s.name == name)
                .unwrap()
                .needs
                .len()
        };
        assert_eq!(relay("relay<Metrics>"), 1);
        assert_eq!(relay("relay<Audit>"), 2);
        let c = crate::adr_0039_native_backend::emit(&p, &src).unwrap();
        assert_eq!(c.matches("// Publish<").count(), 2);
        let mut out = vec![];
        assert_eq!(
            p.command(
                &[b"x"],
                &mut std::io::empty(),
                &mut out,
                &mut vec![],
                &mut crate::allocation::System
            ),
            Some(0)
        );
        assert_eq!(out, b"metrics\napp/hits\naudit\napp/hits\n");
    }

    #[test]
    fn trait_returns_keep_nominal_types_and_exclude_loans_and_owners() {
        let source = include_str!("../tests/programs/trait-values.alu");
        let p = compile(source).unwrap();
        assert_eq!(
            p.command(
                &[],
                &mut std::io::empty(),
                &mut vec![],
                &mut vec![],
                &mut crate::allocation::System
            ),
            Some(0)
        );
        reject(
            &source
                .replace(
                    "trait Meter {",
                    "struct Other { raw: i64, valid: Bool } trait Meter {",
                )
                .replacen("Result<Reading, Fault>", "Result<Other, Fault>", 1),
            "method does not match Meter.read",
        );
        reject(
            &source
                .replace("trait Meter {", "enum Other { Idle, Ready } trait Meter {")
                .replacen("-> Mode;", "-> Other;", 1),
            "method does not match Meter.mode",
        );
        for result in ["Outer", "Result<Outer, Fault>"] {
            reject(
                &format!(
                    "struct Label {{ text: Bytes }} struct Outer {{ inner: Label }}
                    enum Fault {{ Empty }}
                    trait Decoder {{ fn decode(&self, bytes: Bytes) -> {result} from bytes; }}"
                ),
                "cannot return a borrowed view",
            );
        }
        reject(
            r#"use std::fs::*;
            trait PathPolicy { const pattern: Bytes }
            struct Logs implements PathPolicy { const pattern: Bytes = b"*/*.log" }
            struct Held<S> { log: AppendFile<S> }
            trait Driver { fn open(&self) -> Held<Logs>; }"#,
            "or a resource owner",
        );
    }

    #[test]
    fn trait_results_bind_the_same_argument_in_the_body_and_at_each_call() {
        let src = include_str!("../tests/programs/trait-count.alu");
        compile(src).unwrap();
        reject(
            &src.replace("n <= dst.len()", "n <= cmd.len()"),
            "method does not match Reader.read",
        );
        reject(
            &src.replace("Ok(dst.len())", "Ok(cmd.len())"),
            "required count bound",
        );
        reject(
            &src.replace("n <= data.len()", "n <= 1"),
            "required count bound",
        );
        reject(
            &src.replace("Result<{ n: usize | n <= dst.len() },", "Result<usize,"),
            "method does not match Reader.read",
        );
    }

    #[test]
    fn trait_effect_dispatch_uses_the_impl_order_and_stops_at_the_failed_write() {
        let p = compile(include_str!("../tests/programs/trait-effect.alu")).unwrap();
        for (fail, count, bytes) in [(0, 2, &b"bin\nbark\n"[..]), (1, 1, b""), (2, 2, b"bin\n")] {
            let mut out = crate::effects::FailingLine(0, fail, vec![]);
            assert_eq!(
                p.command(
                    &[b"x"],
                    &mut std::io::empty(),
                    &mut out,
                    &mut vec![],
                    &mut crate::allocation::System
                ),
                Some(fail as u8)
            );
            assert_eq!(out.0, count);
            assert_eq!(out.2, bytes);
        }
    }

    #[test]
    fn trait_effect_contract_applies_to_unused_helpers_and_pure_implementations() {
        for effect in ["Suspend", "Stdout", "Emit<Bytes>"] {
            let contract = format!(
                "effect Emit<T> {{ fn emit(data: T) -> Unit; }}
                trait Report {{ fn send(&self) -> Unit needs {effect}; }}"
            );
            for caller in [
                "fn unused<R: Report>(r: &R) -> Unit NEEDS { r.send(); }",
                "struct Quiet { ready: Bool }
                 impl Report for Quiet { fn send(&self) -> Unit {} }
                 fn unused() -> Unit NEEDS { let r = Quiet { ready: false }; r.send(); }",
            ] {
                let src = format!("{contract} {caller}");
                reject(
                    &src.replace("NEEDS", ""),
                    &format!("Report.send requires {effect}"),
                );
                compile(&src.replace("NEEDS", &format!("needs {effect}"))).unwrap();
            }
        }
        reject(
            include_str!("../tests/programs/trait-effect-extra.alu"),
            "requires Stdout beyond the Reporter contract",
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
