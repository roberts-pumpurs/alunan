//! Test only conflicts that survive last use and Boolean path selection.
use crate::{
    adr_0042_reusable_indices::{Conditions as Bounds, Limit},
    adr_0053_conditional_borrows::Conditions,
    adr_0055_disjoint_borrows::{Region, Write},
    data::*,
    diagnostic::{Error, Result},
};
use std::{collections::BTreeMap, time::Instant};
use z3::{Params, SatResult, Solver, ast::Int};

pub struct Proofs<'a> {
    pub remaining: u32,
    pub trace: bool,
    pub signature: &'a Signature,
    pub cache: Option<&'a crate::adr_0038_cache_lifetime::Cache>,
}

#[derive(Hash)]
enum Input<'a> {
    Parameter(&'a str, u64),
    Constant(usize),
    Snapshot(u64),
    SelectedLength(u64),
    Derived(&'a Op),
}

// A proof about a count above u32::MAX can change after a type edit.
// Store the domain in the same input that the cache hashes.
fn maximum(ty: Ty) -> Option<u64> {
    match ty {
        Ty::U8 => Some(u8::MAX.into()),
        Ty::U32 => Some(u32::MAX.into()),
        Ty::U64 => Some(u64::MAX),
        Ty::Usize => Some(crate::adr_0069_compilation_targets::maximum() as u64),
        _ if ty.has_stable_length() => Some(crate::adr_0069_compilation_targets::maximum() as u64),
        _ => None,
    }
}

// Reassignment and handler writes invalidate the slot.
fn inputs<'a>(body: &'a Body, signature: &'a Signature) -> BTreeMap<LocalId, Input<'a>> {
    let repeated = body.repeated_blocks();
    let mut inputs = BTreeMap::new();
    let mut defined = std::collections::BTreeSet::new();
    for ((id, _), (name, ty)) in body
        .locals
        .iter()
        .skip(signature.captures.len())
        .zip(&signature.params)
    {
        if let Some(max) = maximum(*ty) {
            inputs.insert(id, Input::Parameter(name, max));
            defined.insert(id);
        }
    }
    let mut derived = BTreeMap::new();
    let mut unstable = std::collections::BTreeSet::new();
    for (block, code) in body.blocks.iter() {
        // The success edge of `?` defines a fresh local without an instruction.
        if let Exit::Propagate { dest, .. } = code.exit
            && let Some(max) = maximum(body.locals[dest].0)
            && !repeated.contains(&block)
        {
            inputs.insert(dest, Input::Snapshot(max));
        }
        for inst in &code.instructions {
            let id = inst.dest;
            let Some(max) = maximum(body.locals[id].0) else {
                continue;
            };
            if !defined.insert(id) || matches!(inst.op, Op::ForgetCounter) {
                // Multiple arms can initialize one immutable view. Outside
                // a cycle only one arm runs, so keep its length as a fresh
                // snapshot without equating it to any particular source.
                let selected = body.locals[id].0.has_stable_length()
                    && matches!(inst.op, Op::Copy(_))
                    && !repeated.contains(&block)
                    && matches!(
                        inputs.get(&id),
                        Some(Input::Snapshot(_) | Input::SelectedLength(_))
                    );
                if selected {
                    inputs.insert(id, Input::SelectedLength(max));
                } else {
                    inputs.remove(&id);
                }
                unstable.insert(id);
                continue;
            }
            let value = match &inst.op {
                Op::Constant(n)
                | Op::BoundLiteral(n)
                | Op::BoundCall(_, _, Some(n))
                | Op::Array(_, n) => Some(Input::Constant(*n)),
                Op::Bytes(bytes) => Some(Input::Constant(bytes.len())),
                Op::SliceLiteral(parts) => Some(Input::Constant(parts.len())),
                _ if !repeated.contains(&block) => Some(Input::Snapshot(max)),
                _ => None,
            };
            if let Some(value) = value {
                inputs.insert(id, value);
            }
            if matches!(
                inst.op,
                Op::Binary(Binary::Add | Binary::Sub, ..) | Op::Copy(_) | Op::Len(_)
            ) {
                derived.insert(id, &inst.op);
            }
        }
    }
    // Expressions refer to earlier operands. A repeated expression
    // remains stable if each of its inputs is stable across iterations.
    for (dest, op) in derived {
        if unstable.contains(&dest) {
            continue;
        }
        let stable = match op {
            Op::Copy(x) | Op::Len(x) => inputs.contains_key(x),
            Op::Binary(_, x, y) => inputs.contains_key(x) && inputs.contains_key(y),
            _ => unreachable!(),
        };
        if stable {
            inputs.insert(dest, Input::Derived(op));
        }
    }
    inputs
}

// A parameter contract holds on entry. Only keep clauses whose inputs
// still denote the incoming values. Dropping one alternative inside a
// disjunction would strengthen the contract and could hide a conflict.
fn parameter_bounds(
    signature: &Signature,
    body: &Body,
    stable: &BTreeMap<LocalId, Input<'_>>,
) -> Vec<(LocalId, Bounds<LocalId>)> {
    if signature.limits.is_empty() {
        return Vec::new();
    }
    // Lowering emits the parameter assumptions before the function body.
    // Expansion puts each helper's requirements, result and promises in
    // this same prefix. A requirement still needs its own arithmetic proof.
    body.blocks[body.entry]
        .instructions
        .iter()
        .take_while(|inst| {
            matches!(
                inst.op,
                Op::BoundLiteral(_) | Op::BoundCall(..) | Op::AssumeLimit(..) | Op::CheckLimit(..)
            )
        })
        .filter_map(|inst| {
            let Op::AssumeLimit(subject, ref bound) = inst.op else {
                return None;
            };
            if !stable.contains_key(&subject) {
                return None;
            }
            let mut bound = bound.clone();
            bound.clauses.retain(|clause| {
                clause.iter().all(|(_, limit)| match limit {
                    Limit::Literal(_) => true,
                    Limit::Slot(id) => stable.contains_key(id),
                    // The loan reference compares graphs before expansion.
                    // An unexpanded helper supplies no proof for this clause.
                    Limit::Call(..) => false,
                })
            });
            (!bound.clauses.is_empty()).then_some((subject, bound))
        })
        .collect()
}

impl Proofs<'_> {
    pub fn exclude(
        &mut self,
        body: &Body,
        conditions: &Conditions,
        overlap: Option<&(Region, Write)>,
        mut error: Error,
    ) -> Result<()> {
        let start = Instant::now();
        let mut stable = inputs(body, self.signature);
        let mut guards = Vec::new();
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            if let Op::Binary(op, a, b) = inst.op
                && let Some(positive) = conditions.get(inst.dest)
                && stable.contains_key(&a)
                && stable.contains_key(&b)
            {
                guards.push((op, a, b, positive));
                error = error.related(
                    body.sites[inst.site].clone(),
                    format!("guard is {positive}"),
                );
            }
        }
        if guards.is_empty() && overlap.is_none() {
            return Err(error);
        }
        // An unrelated byte literal (for example the value being
        // written) contributes neither a constraint nor a cache input.
        let mut pending = Vec::new();
        for &(_, a, b, _) in &guards {
            pending.extend([a, b]);
        }
        let mut needed = std::collections::BTreeSet::new();
        let mut include_inputs = |pending: &mut Vec<LocalId>| {
            let mut selected = false;
            while let Some(id) = pending.pop() {
                if !needed.insert(id) {
                    continue;
                }
                match stable.get(&id) {
                    Some(Input::SelectedLength(_)) => selected = true,
                    Some(Input::Derived(op)) => match **op {
                        Op::Copy(x) | Op::Len(x) => pending.push(x),
                        Op::Binary(_, x, y) => pending.extend([x, y]),
                        _ => unreachable!(),
                    },
                    _ => {}
                }
            }
            selected
        };
        let selected_guard = include_inputs(&mut pending);
        if let Some((view, write)) = overlap {
            view.inputs(&mut pending);
            write.inputs(&mut pending);
        }
        let contracts = parameter_bounds(self.signature, body, &stable);
        for (subject, bound) in &contracts {
            pending.push(*subject);
            for (_, limit) in bound.clauses.iter().flatten() {
                if let Limit::Slot(id) = limit {
                    pending.push(*id);
                }
            }
        }
        include_inputs(&mut pending);
        stable.retain(|id, _| needed.contains(id));
        // The dataflow pass rediscovers conflicts on every revision.
        // Only reuse the numeric contradiction for this precise query.
        let proof = self.cache.map(|cache| {
            cache.borrow(
                (&stable, &guards, &contracts, overlap),
                crate::constraints::BUDGET,
            )
        });
        if proof.as_ref().is_some_and(|p| p.valid()) {
            if self.trace {
                eprintln!(
                    "reuse borrow({}) bytes {:?} unchanged guards and ranges",
                    self.signature.name, error.span
                );
            }
            return Ok(());
        }
        let solver = Solver::new();
        let mut terms = BTreeMap::new();
        let mut term = |id: LocalId| {
            // Endpoints from different iterations or assignments may
            // disagree even if they reuse one slot.
            if !stable.contains_key(&id) {
                return Int::fresh_const("unknown_offset");
            }
            if let Input::Constant(value) = stable[&id] {
                return Int::from_u64(value as u64);
            }
            terms
                .entry(id)
                .or_insert_with(|| {
                    let x = Int::fresh_const("input");
                    if let Input::Parameter(_, max)
                    | Input::Snapshot(max)
                    | Input::SelectedLength(max) = stable[&id]
                    {
                        solver.assert(x.ge(0));
                        solver.assert(x.le(Int::from_u64(max)));
                    }
                    x
                })
                .clone()
        };
        // These are mathematical equalities only. A subtraction in an
        // untaken branch must never imply its result is nonnegative.
        for (&dest, input) in &stable {
            let Input::Derived(op) = *input else { continue };
            let value = match *op {
                Op::Copy(x) | Op::Len(x) => term(x),
                Op::Binary(Binary::Add, x, y) => term(x) + term(y),
                Op::Binary(Binary::Sub, x, y) => term(x) - term(y),
                _ => unreachable!(),
            };
            solver.assert(term(dest).eq(value));
        }
        for (subject, bound) in &contracts {
            solver.assert(crate::constraints::satisfies(
                &term(*subject),
                bound,
                &mut term,
            ));
        }
        for (op, a, b, positive) in guards {
            let (left, right) = (term(a), term(b));
            let predicate = match op {
                Binary::Lt => left.lt(&right),
                Binary::Le => left.le(&right),
                Binary::Gt => left.gt(&right),
                Binary::Ge => left.ge(&right),
                Binary::Eq => left.eq(&right),
                Binary::Ne => left.ne(&right),
                Binary::Add | Binary::Sub | Binary::Mul | Binary::Div | Binary::Rem => {
                    unreachable!("Boolean condition")
                }
            };
            solver.assert(if positive { predicate } else { predicate.not() });
        }
        if let Some((view, write)) = overlap {
            solver.assert(write.overlaps(view, term));
            error
                .message
                .push_str(", cannot prove the byte ranges are disjoint");
        }
        // Borrow queries share the thread context with earlier functions.
        let before = crate::constraints::work(solver.get_statistics());
        let result = if self.remaining == 0 {
            SatResult::Unknown
        } else {
            let mut params = Params::new();
            params.set_u32("rlimit", self.remaining);
            solver
                .set_params(&params)
                .map_err(|e| Error::new(error.span.clone(), e.to_string()))?;
            solver.check()
        };
        let after = crate::constraints::work(solver.get_statistics());
        self.remaining = self.remaining.saturating_sub(after.wrapping_sub(before));
        if self.trace {
            eprintln!(
                "borrow proof {} bytes {:?} {result:?} {:?}",
                self.signature.name,
                error.span,
                start.elapsed()
            );
        }
        match result {
            SatResult::Unsat => {
                if let Some(proof) = proof
                    && let Err(error) = proof.publish()
                    && self.trace
                {
                    eprintln!("could not save borrow({}): {error}", self.signature.name);
                }
                Ok(())
            }
            SatResult::Unknown => {
                error.message = "inconclusive safety check, cannot prove the borrow and access guards are disjoint within the function budget".into();
                Err(error)
            }
            SatResult::Sat => {
                // A model witnesses the displayed comparisons only. Other
                // path constraints and the values of calls are unknown.
                // A selected length is independent of its possible sources
                // in the solver. Its model need not realize the source choice.
                if !selected_guard && let Some(model) = solver.get_model() {
                    let values = terms
                        .iter()
                        .filter_map(|(id, x)| {
                            let Input::Parameter(name, _) = stable[id] else {
                                return None;
                            };
                            let suffix = if body.locals[*id].0.has_stable_length() {
                                ".len()"
                            } else {
                                ""
                            };
                            Some(format!(
                                "{name}{suffix} = {}",
                                model.eval(x, true)?.as_u64()?
                            ))
                        })
                        .collect::<Vec<_>>();
                    if !values.is_empty() {
                        error.message.push_str(&format!(
                            " (numeric guards overlap for {})",
                            values.join(", ")
                        ));
                    }
                }
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::compile;

    const SAFE: &str = include_str!("../tests/programs/guarded-view.alu");
    const OVERLAP: &str = include_str!("../tests/programs/overlapping-guards.alu");

    #[test]
    fn checks_conjunctions_early_returns_and_derived_views() {
        compile(SAFE).unwrap();
        let direct = SAFE.replace("mid <= lower && lower <= index", "mid <= index");
        compile(&direct).unwrap();
        let early = direct
            .replace("if mid <= index {", "if index < mid { return (); }")
            .replace("    }\n    discard", "    discard");
        compile(&early).unwrap();
        for source in [
            OVERLAP.to_string(),
            SAFE.replace("mid <= lower && ", ""),
            early.replace("index < mid { return", "index <= lower { return"),
            direct
                .replace("    let line", "    let mut i = index; let line")
                .replace("if index < mid", "if i < mid")
                .replace("if mid <= index", "i = lower; if mid <= i"),
        ] {
            let error = compile(&source).err().unwrap();
            assert!(
                error.message.contains("invalidate borrowed bytes"),
                "{error:?}"
            );
            assert_eq!(&source[error.span], "left[0]");
        }
    }

    #[test]
    fn guard_width_each_ordering_pair_agrees_with_a_finite_reference() {
        type Compare = fn(usize, usize) -> bool;
        let operators: [(&str, Compare); 6] = [
            ("<", |a, b| a < b),
            ("<=", |a, b| a <= b),
            (">", |a, b| a > b),
            (">=", |a, b| a >= b),
            ("==", |a, b| a == b),
            ("!=", |a, b| a != b),
        ];
        let template = include_str!("../tests/programs/conditional-conflict.alu")
            .replace("takeLeft: Bool", "x: usize, y: usize");
        for (first, select) in operators {
            for (second, clear) in operators {
                let src = template
                    .replacen("takeLeft", &format!("x {first} y"), 1)
                    .replace("takeLeft", &format!("y {second} x"));
                // Two distinct values and equality cover every ordering.
                let conflict = [(0, 0), (0, 1), (1, 0)]
                    .into_iter()
                    .any(|(x, y)| select(x, y) && clear(y, x));
                for width in ["usize", "u8", "u32", "u64"] {
                    let source = src.replace("usize", width);
                    let error = compile(&source).err();
                    assert_eq!(error.is_some(), conflict, "{source} {error:?}");
                    if let Some(error) = error {
                        assert!(error.message.contains("guards overlap"), "{error:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn exhausting_the_budget_cannot_authorize_a_write() {
        let program = compile(SAFE).unwrap();
        for remaining in [0, 1] {
            let mut proofs = Proofs {
                signature: &program.signatures[0],
                cache: None,
                remaining,
                trace: false,
            };
            let error = crate::adr_0060_loan_analysis::check(
                &program.bodies[0],
                &mut proofs,
                &program.signatures,
                &[],
                &program.aliases,
            )
            .unwrap_err();
            assert_eq!(&SAFE[error.span.clone()], "left[0]");
            assert!(
                error.message.contains("inconclusive safety check"),
                "{error:?}"
            );
            assert_eq!(proofs.remaining, 0);
        }
    }
}

#[cfg(test)]
mod snapshots {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../tests/programs/guarded-snapshot.alu");

    #[test]
    fn guarded_snapshot_survives_early_exits_completed_loops_and_propagation() {
        let after = SOURCE.replace(
            "if mid == 0 { return (); }",
            "let mut n = 0; while n < mid { n += 1; }",
        );
        let propagated = SOURCE
            .split("fn main")
            .next()
            .unwrap()
            .replace("-> Unit needs", "-> Result<Unit, Overflow> needs")
            .replace("return ();", "return Ok(());")
            .replace(
                "let index = args.len();",
                "let index = checkedAdd(args.len(), 1)?;",
            )
            .replace("Stdout.line(line);", "Stdout.line(line); Ok(())");
        for source in [SOURCE, &after, &propagated] {
            compile(source).unwrap();
            let bad = source.replace("index < mid", "index <= mid");
            let err = compile(&bad).err().unwrap();
            assert!(err.message.contains("ranges are disjoint"), "{err:?}");
            assert_eq!(&bad[err.span], "left[0]");
        }
    }

    #[test]
    fn guarded_snapshot_keeps_repeated_calls_and_reassignments_separate() {
        let repeated = SOURCE
            .replace(
                "if mid == 0 { return (); }",
                "let mut n = 0; while n < mid { n += 1;",
            )
            .replace("let index = args.len();", "let index = n;")
            .replace("Stdout.line(line);", "Stdout.line(line); }");
        let reset = include_str!("../tests/programs/guarded-snapshot-reset.alu");
        for source in [reset, &repeated] {
            let err = compile(source).err().unwrap();
            assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
            assert_eq!(&source[err.span], "left[0]");
        }
    }
}

#[cfg(test)]
mod lengths {
    use crate::compiler::compile;

    #[test]
    fn length_guard_uses_fixed_lengths_and_separates_fresh_views_inside_a_loop() {
        let source = include_str!("../tests/programs/length-guard.alu");
        for (init, limit) in [("b\"xy\"", 2), ("[0u8; 3]", 3), ("&[\"a\", \"b\"]", 2)] {
            let code = source
                .replace("let saved = data;", &format!("let fixed = {init};"))
                .replace("data.len() < mid", &format!("fixed.len() < {limit}"))
                .replace("mid <= saved.len()", "true");
            compile(&code).unwrap();
            let wrong = code.replace("fixed.len() <", "fixed.len() <=");
            let error = compile(&wrong).err().unwrap();
            assert!(
                error.message.contains("invalidate borrowed bytes"),
                "{error:?}"
            );
        }
        let fresh = source.replace("let saved = data;", "").replace(
            "let line =",
            "let saved = if i == 0 { data } else { other }; let line =",
        );
        let error = compile(&fresh).err().unwrap();
        assert!(
            error.message.contains("invalidate borrowed bytes"),
            "{error:?}"
        );
    }
}

#[cfg(test)]
mod contracts {
    use crate::compiler::compile;

    #[test]
    fn borrow_contract_preserves_every_possible_endpoint() {
        let template = include_str!("../tests/programs/borrow-contract.alu");
        let (functions, _) = template.split_once("fn main").unwrap();
        for first in ["0", "1", "data.len()"] {
            for second in ["0", "1", "data.len()"] {
                let source = functions.replace(
                    "k == 0 || k == data.len()",
                    &format!("k == {first} || k == {second}"),
                );
                // Only 1 can be both nonzero and strictly below the length.
                if first == "1" || second == "1" {
                    let error = compile(&source).err().unwrap();
                    assert_eq!(&source[error.span], "left[0]");
                } else {
                    compile(&source).unwrap();
                }
            }
        }
        let dynamic = functions.replace(
            "{ k: usize | (k == 0 || k == data.len()) }",
            "Either(one(data.len()))",
        );
        let source = format!(
            "fn one(n: usize) -> usize {{ 1 }}
            type Either(limit: usize) = {{ k: usize | (k == 0 || k == limit) }};
            {dynamic}"
        );
        let error = compile(&source).err().unwrap();
        assert_eq!(&source[error.span], "left[0]");
    }
}
