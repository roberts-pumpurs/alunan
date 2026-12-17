use crate::data::{
    Body, Exit, LocalId, Op, PathCheck, Place, PredicateSite, Signature, Span, Target, Ty,
};
use crate::diagnostic::{Error, Result};
use std::collections::{BTreeMap, HashMap, HashSet};

mod assembled;

#[derive(Default)]
pub struct Checks {
    pub literals: Vec<LiteralCheck>,
    pub redundant: HashSet<LocalId>,
}

pub struct LiteralCheck {
    pub predicate: usize,
    pub bytes: std::sync::Arc<[u8]>,
    pub site: Span,
    pub literal: Span,
}

// Dynamic paths must agree on every required fact. A literal can
// discharge its own missing facts in the bounded interpreter.
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Origin {
    Dynamic,
    Literal(LocalId),
}

#[derive(Default, Clone, PartialEq, Eq)]
struct Evidence(HashMap<Origin, HashSet<usize>>);

impl Evidence {
    fn dynamic() -> Self {
        Self(HashMap::from([(Origin::Dynamic, HashSet::new())]))
    }

    fn literal(id: LocalId) -> Self {
        Self(HashMap::from([(Origin::Literal(id), HashSet::new())]))
    }

    fn require(&mut self, predicate: usize) -> Option<Vec<LocalId>> {
        if self
            .0
            .get(&Origin::Dynamic)
            .is_some_and(|known| !known.contains(&predicate))
        {
            return None;
        }
        let mut pending = vec![];
        for (&source, known) in &mut self.0 {
            if let Origin::Literal(id) = source
                && known.insert(predicate)
            {
                pending.push(id);
            }
        }
        Some(pending)
    }

    fn proves(&self, predicate: usize, rules: &crate::adr_0033_checked_paths::Rules) -> bool {
        self.0
            .values()
            .all(|known| known.iter().any(|&p| rules.same(p, predicate)))
    }

    fn component(&self, rules: &crate::adr_0033_checked_paths::Rules) -> bool {
        !self.0.is_empty()
            && self
                .0
                .values()
                .all(|known| known.iter().any(|&p| rules.proves_component(p)))
    }

    fn establish(&mut self, predicate: usize) {
        if self.0.is_empty() {
            self.0.insert(Origin::Dynamic, HashSet::new());
        }
        for facts in self.0.values_mut() {
            facts.insert(predicate);
        }
    }

    fn join(&mut self, previous: &Self) {
        for (&source, facts) in &previous.0 {
            self.0
                .entry(source)
                .and_modify(|existing| existing.retain(|p| facts.contains(p)))
                .or_insert_with(|| facts.clone());
        }
    }
}

// A successful guard establishes a fact about one immutable byte view.
// Re-executing a definition in a loop replaces that view, even at the same slot.
pub fn check(
    sig: &Signature,
    body: &Body,
    functions: &[Signature],
    services: &[crate::effects::Service],
    aliases: &crate::aliases::Aliases,
    rules: &crate::adr_0033_checked_paths::Rules,
) -> Result<Checks> {
    if !body
        .blocks
        .values()
        .flat_map(|b| &b.instructions)
        .any(|i| match &i.op {
            Op::CheckPredicate(..) | Op::OpenFile { .. } => true,
            Op::Call(Target::Function(call), ..) => rules.contains(call.function),
            _ => false,
        })
    {
        return Ok(Checks::default());
    }
    let mut redundant = HashSet::new();
    let mut literals = la_arena::ArenaMap::new();
    let mut pending = BTreeMap::new();
    let mut paths = BTreeMap::new();
    let params: Vec<_> = body
        .locals
        .iter()
        .skip(sig.captures.len())
        .map(|(id, _)| id)
        .collect();
    let mut facts = HashMap::<Place, Evidence>::new();
    for &(i, predicate) in &sig.predicates {
        facts
            .entry(Place::whole(params[i]))
            .or_default()
            .establish(predicate.index(aliases));
    }
    // A projection has one definition. A guard on row.text also
    // establishes the fact for a later projection of that field.
    let mut projections = la_arena::ArenaMap::new();
    for inst in body.blocks.values().flat_map(|b| &b.instructions) {
        if let Op::Field(src, index) = inst.op {
            projections.insert(inst.dest, Place::field(src, index));
        }
    }
    let guards = HashMap::<LocalId, (LocalId, usize, bool)>::new();
    let mut incoming = HashMap::from([(body.entry, (facts, guards))]);
    let mut errors = vec![];
    let mut work = vec![body.entry];
    while let Some(id) = work.pop() {
        let block = &body.blocks[id];
        let (mut facts, mut guards) = incoming[&id].clone();
        for (index, inst) in block.instructions.iter().enumerate() {
            let dest = Place::whole(inst.dest);
            facts.remove(&dest);
            if let Some(record) = body.locals[inst.dest].0.record() {
                for i in 0..record.width {
                    facts.remove(&Place::field(inst.dest, i));
                }
            }
            guards.retain(|test, (arg, _, _)| {
                *test != inst.dest
                    && *arg != inst.dest
                    && projections
                        .get(*arg)
                        .is_none_or(|place| place.local != inst.dest)
            });
            match &inst.op {
                Op::Bytes(bytes) => {
                    literals.insert(inst.dest, (bytes, &body.sites[inst.site]));
                    facts.insert(dest, Evidence::literal(inst.dest));
                }
                Op::OpenFile {
                    path, dir, pattern, ..
                } => {
                    let rule = match pattern {
                        PathCheck::Proven => unreachable!("checked before erasure"),
                        PathCheck::Raw(rule) | PathCheck::Checked(rule) => {
                            rule.as_ref().map(|(r, p)| (aliases.records.by_id(*r), p))
                        }
                    };
                    let policy = rule.map(|(r, _)| r);
                    let evidence = facts.get(&Place::whole(*path));
                    // A join may introduce new dynamic bytes. A literal can
                    // discharge its own obligation only for a known pattern.
                    redundant.remove(&inst.dest);
                    let proven = evidence.is_some_and(|e| {
                        !e.0.is_empty()
                            && e.0.iter().all(|(origin, known)| {
                                matches!(origin, Origin::Literal(_)) && policy.is_some()
                                    || known.iter().any(|&p| rules.proves_path(p, policy))
                            })
                    });
                    let assembled = || {
                        let PathCheck::Checked(Some((_, rule))) = pattern else {
                            return false;
                        };
                        assembled::components(body, id, index, *path, rule).is_some_and(|sources| {
                            sources.into_iter().all(|src| {
                                facts
                                    .get(&Place::whole(src))
                                    .is_some_and(|e| e.component(rules))
                            })
                        })
                    };
                    if proven || assembled() {
                        redundant.insert(inst.dest);
                    } else if matches!(pattern, PathCheck::Checked(_)) {
                        let scope = body.locals[*dir].0.file_policy().unwrap();
                        let name = scope.policy.name(aliases, &sig.file_parameters);
                        let mut err = Error::new(
                            body.sites[inst.site].clone(),
                            format!("openChecked requires a name checked against {name}.pattern"),
                        )
                        .related(sig.span.clone(), format!("directory policy is {name}"));
                        if let Some(pred) = evidence.and_then(|e| e.0.values().flatten().min()) {
                            err = err.related(
                                functions[*pred].span.clone(),
                                "this predicate does not establish the required path rule on every path",
                            );
                        }
                        errors.push(err);
                    }
                    let (Some(evidence), Some((record, rule))) = (evidence, rule) else {
                        continue;
                    };
                    // A join can discover the same literal on several visits.
                    // Check each literal once for each open it reaches.
                    for origin in evidence.0.keys() {
                        if let Origin::Literal(id) = *origin {
                            paths.insert((inst.dest, id), (record, rule, inst.site));
                        }
                    }
                }
                Op::CheckPredicate(arg, pred, site) => {
                    if let Some(evidence) = facts.get_mut(&Place::whole(*arg))
                        && let Some(missing) = evidence.require(*pred)
                    {
                        for id in missing {
                            let (bytes, literal) = literals[id];
                            pending
                                .entry((inst.dest, id))
                                .or_insert_with(|| LiteralCheck {
                                    predicate: *pred,
                                    bytes: bytes.clone(),
                                    site: match site {
                                        PredicateSite::Return => sig.span.clone(),
                                        PredicateSite::Value => body.sites[inst.site].clone(),
                                    },
                                    literal: literal.clone(),
                                });
                        }
                        continue;
                    }
                    let f = &functions[*pred];
                    let mut error = match site {
                        PredicateSite::Return => Error::new(
                            body.sites[inst.site].clone(),
                            format!(
                                "cannot prove {} for this return value on every path",
                                f.name
                            ),
                        )
                        .related(
                            sig.span.clone(),
                            "declared return type requires this predicate",
                        )
                        .related(f.span.clone(), "check this predicate before returning"),
                        PredicateSite::Value => Error::new(
                            body.sites[inst.site].clone(),
                            format!("cannot prove {} for this argument on every path", f.name),
                        )
                        .related(f.span.clone(), "check this predicate before the call"),
                    };
                    if let Some(span) = body.directory_sites.get(inst.dest) {
                        error = error
                            .related(span.clone(), format!("this directory requires {}", f.name));
                        if let Some(known) = facts
                            .get(&Place::whole(*arg))
                            .and_then(|e| e.0.values().flatten().filter(|&&i| i != *pred).min())
                        {
                            let guard =
                                body.blocks
                                    .values()
                                    .flat_map(|b| &b.instructions)
                                    .find(|i| {
                                        matches!(&i.op, Op::Call(Target::Function(call),args,_)
                                    if call.function == *known && args.first() == Some(arg))
                                    });
                            if let Some(guard) = guard {
                                error = error.related(
                                    body.sites[guard.site].clone(),
                                    format!("this check establishes {}", functions[*known].name),
                                );
                            }
                        }
                    }
                    errors.push(error);
                }
                Op::Call(target, ..) if body.locals[inst.dest].0 == Ty::Bytes => {
                    if let Some(predicate) = target
                        .signature(functions, services)
                        .and_then(|callee| callee.result_predicate)
                    {
                        facts
                            .entry(dest)
                            .or_default()
                            .establish(predicate.index(aliases));
                    }
                }
                Op::Call(Target::Function(call), args, _) if rules.contains(call.function) => {
                    // Reconsider the call on every visit. Another incoming
                    // edge may have removed a previously established fact.
                    if facts
                        .get(&Place::whole(args[0]))
                        .is_some_and(|evidence| evidence.proves(call.function, rules))
                    {
                        redundant.insert(inst.dest);
                    } else {
                        redundant.remove(&inst.dest);
                    }
                    guards.insert(inst.dest, (args[0], call.function, true));
                }
                Op::Not(src) => {
                    if let Some(&(arg, pred, positive)) = guards.get(src) {
                        guards.insert(inst.dest, (arg, pred, !positive));
                    }
                }
                Op::Record(values) => {
                    for (i, &id) in values.iter().enumerate() {
                        if let Some(proof) = facts.get(&Place::whole(id)).cloned() {
                            facts.insert(Place::field(inst.dest, i), proof);
                        }
                    }
                }
                Op::Field(src, index) => {
                    if let Some(proof) = facts.get(&Place::field(*src, *index)).cloned() {
                        facts.insert(dest, proof);
                    }
                    let r = body.locals[*src].0.record().unwrap();
                    if let Some(crate::adr_0035_library_policies::Requirement::Predicate(p)) =
                        aliases.records.get(r).fields[*index].requirement
                    {
                        facts.entry(dest).or_default().establish(p);
                    }
                }
                Op::Copy(src) | Op::Take(src) => {
                    if let Some(record) = body.locals[inst.dest].0.record() {
                        for i in 0..record.width {
                            let field = Place::field(inst.dest, i);
                            if let Some(proof) = facts.get(&Place::field(*src, i)).cloned() {
                                facts.insert(field, proof);
                            } else if aliases.records.get(record).fields[i].ty == Ty::Bytes {
                                facts.insert(field, Evidence::dynamic());
                            }
                        }
                    } else if let Some(inherited) = facts.get(&Place::whole(*src)).cloned() {
                        facts.insert(dest, inherited);
                    } else if body.locals[inst.dest].0 == Ty::Bytes {
                        // Each arm copies its value into the same result.
                        // A missing entry would erase the other arm's literals.
                        facts.insert(dest, Evidence::dynamic());
                    }
                    if let Some(&guard) = guards.get(src) {
                        guards.insert(inst.dest, guard);
                    }
                }
                _ => {}
            }
        }
        let mut visit = |next, extra: Option<(LocalId, usize)>| {
            let mut out = facts.clone();
            if let Some((arg, predicate)) = extra {
                out.entry(Place::whole(arg))
                    .or_default()
                    .establish(predicate);
                if let Some(&field) = projections.get(arg) {
                    out.entry(field).or_default().establish(predicate);
                }
            }
            if let Some((old, previous)) = incoming.get_mut(&next) {
                out.retain(|arg, evidence| {
                    let Some(before) = old.get(arg) else {
                        return false;
                    };
                    evidence.join(before);
                    true
                });
                let n = previous.len();
                previous.retain(|test, guard| guards.get(test) == Some(guard));
                if *old == out && previous.len() == n {
                    return;
                }
                *old = out;
            } else {
                incoming.insert(next, (out, guards.clone()));
            }
            work.push(next);
        };
        match block.exit {
            Exit::Branch { test, yes, no } => {
                for (next, branch) in [(yes, true), (no, false)] {
                    visit(
                        next,
                        guards
                            .get(&test)
                            .and_then(|&(a, p, b)| (b == branch).then_some((a, p))),
                    );
                }
            }
            Exit::Jump(next) => visit(next, None),
            Exit::Propagate {
                success, failure, ..
            } => {
                visit(success, None);
                visit(failure, None);
            }
            Exit::Diverge | Exit::Return(_) => {}
        }
    }
    for ((_, id), (record, rule, site)) in paths {
        let (bytes, literal) = literals[id];
        if !crate::adr_0029_scoped_io::append::matches(rule, bytes) {
            let name = &aliases.records.get(record).name;
            errors.push(
                Error::new(
                    literal.clone(),
                    format!("path does not match {name}.pattern"),
                )
                .related(
                    body.sites[site].clone(),
                    "directory policy applies at this open",
                ),
            );
        }
    }
    Error::combine(errors).map_or_else(
        || {
            Ok(Checks {
                literals: pending.into_values().collect(),
                redundant,
            })
        },
        Err,
    )
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn merged_predicates_require_all_dynamic_and_literal_alternatives() {
        let options = [
            ("guarded", true),
            ("unchecked", false),
            (r#"b"yes""#, true),
            (r#"b"""#, false),
        ];
        for (left, a) in options {
            for (right, b) in options {
                let source = format!(
                    r#"
                    type Word = {{ x: Bytes | present(x) }};
                    fn present(x: Bytes) -> Bool {{ x.len() > 0 }}
                    fn choose(flag: Bool, guarded: Bytes, unchecked: Bytes)
                        -> Word from {{ guarded, unchecked }} {{
                        if !present(guarded) {{ return b"backup"; }}
                        let selected = if flag {{ {left} }} else {{ {right} }};
                        selected
                    }}
                "#
                );
                let error = compile(&source).err();
                assert_eq!(error.is_none(), a && b, "{left}, {right}: {error:?}");
                if let Some(error) = error {
                    assert!(
                        error.message.contains("cannot prove present")
                            || error.message.contains("present rejects this byte literal"),
                        "{error:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn literal_predicates_evaluate_the_pilots_actual_match_loop() {
        let pilot = include_str!("../examples/grep.alu");
        let mut source = pilot.to_string();
        for (i, literal) in ["ark", r"\x00\xFF", "a b"].iter().enumerate() {
            source.push_str(&format!(
                r#"fn good{i}() -> Unit {{ let p: SearchPattern = b"{literal}"; }}"#
            ));
        }
        compile(&source).unwrap();
        source.push_str(r#"fn bad() -> Unit { let p: SearchPattern = b"ark\n"; }"#);
        let err = compile(&source).err().unwrap();
        assert_eq!(&source[err.span], r#"b"ark\n""#);
        assert!(
            err.message
                .contains("validPattern rejects this byte literal")
        );
    }

    #[test]
    fn literal_predicates_require_explicit_guards_for_unsupported_operations() {
        let source = r#"
            type Valid = { x: Bytes | valid(x) };
            fn valid(x: Bytes) -> Bool {
                match utf8(x) { Ok(_) => true, Err(_: Utf8Error) => false }
            }
            fn useIt(x: Valid) -> Unit {}
            fn run() -> Unit { let x = b"abc"; useIt(x); }
        "#;
        let err = compile(source).err().unwrap();
        assert!(err.message.contains("use an explicit guard"), "{err:?}");
        compile(&source.replace("useIt(x);", "if valid(x) { useIt(x); }")).unwrap();
    }

    #[test]
    fn predicate_guards_follow_the_checked_argument_on_every_path() {
        let source = crate::compiler::helpers(include_str!("../tests/programs/predicate.alu"));
        for s in [
            source.to_owned(),
            source
                .replace("let checked: Nonempty = a;", "")
                .replace("forward(checked)", "forward(a)"),
        ] {
            let program = compile(&s).unwrap();
            let report = program.reporter("report");
            assert_eq!(report.report(b"", b"x", &mut vec![]), Ok(false));
            assert_eq!(report.report(b"x", b"", &mut vec![]), Ok(true));
        }
        let wrong = include_str!("../tests/programs/wrong-view.alu");
        for s in [
            wrong.to_owned(),
            source.replace("!present(a)", "present(a)"),
            source.replace("return Ok(false);", "discard true;"),
            source.replace("Nonempty = a;", "Nonempty = b;"),
        ] {
            let err = compile(&s).err().unwrap();
            assert!(err.message.contains("cannot prove present"), "{err:?}");
        }
    }

    #[test]
    fn predicate_guards_require_a_total_pure_function_and_checked_inputs() {
        let source = crate::compiler::helpers(include_str!("../tests/programs/predicate.alu"));
        for (s, reason) in [
            (
                source.replace("Bool { s.len() > 0 }", "Bool needs Stall { s.len() > 0 }"),
                "effect-free",
            ),
            (source.replace("s.len() > 0", "present(s)"), "recursive"),
            (source.replace("present(s) };", "present(t) };"), "binder"),
            (
                source.replace("fn report(a: Bytes", "fn main(a: Nonempty"),
                "host arguments",
            ),
        ] {
            let err = compile(&s).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
        }
    }

    #[test]
    fn predicate_guards_survive_short_circuit_edges_and_saved_checks() {
        let source = include_str!("../tests/programs/guard-and.alu");
        let saved = source.replace(
            "if present(value) && args.len() == 2",
            "let valid = present(value); if args.len() == 2 && valid",
        );
        for s in [
            source.to_owned(),
            saved.clone(),
            source.replace(
                "if present(value) && args.len() == 2 { output(value); }",
                "if !(present(value) && args.len() == 2) { return 1; } output(value);",
            ),
            source.replace(
                "if present(value) && args.len() == 2 { output(value); }",
                "let chosen = if present(value) && args.len() == 2 { output(value) } else { () };",
            ),
        ] {
            compile(&s).unwrap();
        }
        let wrong = include_str!("../tests/programs/wrong-guard.alu");
        for s in [
            wrong.to_string(),
            saved.replace("let valid", "let mut valid").replace(
                "if args.len() == 2",
                "if args.len() > 1 { valid = true; } if args.len() == 2",
            ),
            source.replace(
                "if present(value) && args.len() == 2 { output(value); }",
                "if present(value) && args.len() == 2 { return 1; } output(value);",
            ),
        ] {
            let error = compile(&s).err().unwrap();
            assert!(error.message.contains("cannot prove present"), "{error:?}");
            assert_eq!(&s[error.span], "value");
        }
    }
}
