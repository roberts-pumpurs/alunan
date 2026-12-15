use crate::data::{Body, Exit, LocalId, Op, PredicateSite, Signature, Span, Target, Ty};
use crate::diagnostic::{Error, Result};
use std::collections::{BTreeMap, HashMap, HashSet};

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

// Only a unique definition can identify a literal. The two sides of an
// if can assign different bytes to the same slot, even at equal lengths.
fn literals(body: &Body) -> la_arena::ArenaMap<LocalId, &crate::data::Instruction> {
    let mut defs = la_arena::ArenaMap::new();
    for inst in body.blocks.values().flat_map(|b| &b.instructions) {
        let single = if defs.get(inst.dest).is_none() {
            Some(inst)
        } else {
            None
        };
        defs.insert(inst.dest, single);
    }
    let mut origins = la_arena::ArenaMap::new();
    for (id, def) in defs.iter() {
        let Some(inst) = *def else { continue };
        match &inst.op {
            Op::Bytes(_) => {
                origins.insert(id, inst);
            }
            Op::Copy(prev) if let Some(&origin) = origins.get(*prev) => {
                origins.insert(id, origin);
            }
            _ => {}
        }
    }
    origins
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
            Op::CheckPredicate(..) => true,
            Op::Call(Target::Function(call), ..) => rules.contains(call.function),
            _ => false,
        })
    {
        return Ok(Checks::default());
    }
    let mut redundant = HashSet::new();
    let literals = literals(body);
    let mut pending = BTreeMap::new();
    let params: Vec<_> = body
        .locals
        .iter()
        .skip(sig.captures.len())
        .map(|(id, _)| id)
        .collect();
    let facts: HashSet<_> = sig
        .predicates
        .iter()
        .map(|&(i, p)| (params[i], p))
        .collect();
    let guards = HashMap::<LocalId, (LocalId, usize, bool)>::new();
    let mut incoming = HashMap::from([(body.entry, (facts, guards))]);
    let mut errors = vec![];
    let mut work = vec![body.entry];
    while let Some(id) = work.pop() {
        let block = &body.blocks[id];
        let (mut facts, mut guards) = incoming[&id].clone();
        for inst in &block.instructions {
            facts.retain(|(value, _)| *value != inst.dest);
            guards.retain(|test, (arg, _, _)| *test != inst.dest && *arg != inst.dest);
            match &inst.op {
                Op::CheckPredicate(arg, pred, site) if !facts.contains(&(*arg, *pred)) => {
                    if let Some(origin) = literals.get(*arg)
                        && let Op::Bytes(bytes) = &origin.op
                    {
                        pending.entry(inst.dest).or_insert_with(|| LiteralCheck {
                            predicate: *pred,
                            bytes: bytes.clone(),
                            site: match site {
                                PredicateSite::Return => sig.span.clone(),
                                PredicateSite::Value => inst.span.clone(),
                            },
                            literal: origin.span.clone(),
                        });
                        facts.insert((*arg, *pred));
                        continue;
                    }
                    let f = &functions[*pred];
                    let error = match site {
                        PredicateSite::Return => Error::new(
                            inst.span.clone(),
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
                            inst.span.clone(),
                            format!("cannot prove {} for this argument on every path", f.name),
                        )
                        .related(f.span.clone(), "check this predicate before the call"),
                    };
                    errors.push(error);
                }
                Op::Call(target, ..) if body.locals[inst.dest].0 == Ty::Bytes => {
                    if let Some(predicate) = target
                        .signature(functions, services)
                        .and_then(|callee| callee.result_predicate)
                    {
                        facts.insert((inst.dest, predicate));
                    }
                }
                Op::Call(Target::Function(call), args, _) if rules.contains(call.function) => {
                    // Reconsider the call on every visit. Another incoming
                    // edge may have removed a previously established fact.
                    if facts
                        .iter()
                        .any(|&(v, p)| v == args[0] && rules.same(p, call.function))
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
                Op::Copy(src) => {
                    if body.locals[inst.dest].0 == Ty::Bytes
                        && let Ty::Record(r) | Ty::SelfRef(r) = body.locals[*src].0
                        && let Some(crate::adr_0035_library_policies::Requirement::Predicate(p)) =
                            aliases.records[r.id].requirement
                    {
                        facts.insert((inst.dest, p));
                    }
                    if let Some(&guard) = guards.get(src) {
                        guards.insert(inst.dest, guard);
                    }
                    let inherited: Vec<_> = facts
                        .iter()
                        .filter(|(arg, _)| arg == src)
                        .map(|(_, pred)| (inst.dest, *pred))
                        .collect();
                    facts.extend(inherited);
                }
                _ => {}
            }
        }
        let mut visit = |next, extra: Option<(LocalId, usize)>| {
            let mut out = facts.clone();
            out.extend(extra);
            if let Some((old, previous)) = incoming.get_mut(&next) {
                let n = old.len() + previous.len();
                old.retain(|fact| out.contains(fact));
                previous.retain(|test, guard| guards.get(test) == Some(guard));
                if old.len() + previous.len() == n {
                    return;
                }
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
        let source = include_str!("../tests/programs/predicate.alu");
        for s in [
            source.to_owned(),
            source
                .replace("let checked: Nonempty = a;", "")
                .replace("forward(checked)", "forward(a)"),
        ] {
            let program = compile(&s).unwrap();
            let report = program.reporter().unwrap();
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
        let source = include_str!("../tests/programs/predicate.alu");
        for (s, reason) in [
            (
                source.replace("Bool { s.len() > 0 }", "Bool needs Stall { s.len() > 0 }"),
                "effect-free",
            ),
            (source.replace("s.len() > 0", "present(s)"), "recursive"),
            (source.replace("present(s) };", "present(t) };"), "binder"),
            (source.replace("a: Bytes", "a: Nonempty"), "host arguments"),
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
