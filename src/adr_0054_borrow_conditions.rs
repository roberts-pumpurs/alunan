//! Test only conflicts that survive last use and Boolean path selection.
use crate::{
    adr_0053_conditional_borrows::Conditions,
    adr_0055_disjoint_borrows::{Region, Write},
    data::*,
    diagnostic::{Error, Result},
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use z3::{Params, SatResult, Solver, ast::Int};

pub struct Proofs<'a> {
    pub remaining: Duration,
    pub trace: bool,
    pub signature: &'a Signature,
}

enum Input<'a> {
    Parameter(&'a str),
    Constant(usize),
    Snapshot,
    Derived,
}

// Only a single definition in the entry block or a parameter has
// one stable identity for this activation. Literals are loop invariant.
// Reassignment and handler writes invalidate the slot.
fn inputs<'a>(body: &Body, signature: &'a Signature) -> BTreeMap<LocalId, Input<'a>> {
    let repeated_entry = body
        .blocks
        .values()
        .any(|b| b.exit.successors().any(|next| next == body.entry));
    let mut inputs = BTreeMap::new();
    let mut defined = std::collections::BTreeSet::new();
    for ((id, _), (name, ty)) in body
        .locals
        .iter()
        .skip(signature.captures.len())
        .zip(&signature.params)
    {
        if *ty == Ty::Usize {
            inputs.insert(id, Input::Parameter(name));
            defined.insert(id);
        }
    }
    let mut derived = BTreeMap::new();
    let mut unstable = std::collections::BTreeSet::new();
    for (block, code) in body.blocks.iter() {
        for inst in &code.instructions {
            let id = inst.dest;
            if body.locals[id].0 != Ty::Usize {
                continue;
            }
            if !defined.insert(id) || matches!(inst.op, Op::ForgetCounter) {
                inputs.remove(&id);
                unstable.insert(id);
            } else if let Op::Constant(n) = inst.op {
                inputs.insert(id, Input::Constant(n));
            } else if block == body.entry && !repeated_entry {
                inputs.insert(id, Input::Snapshot);
            }
            if matches!(
                inst.op,
                Op::Binary(Binary::Add | Binary::Sub, ..) | Op::Copy(_)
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
            Op::Copy(x) => inputs.contains_key(x),
            Op::Binary(_, x, y) => inputs.contains_key(x) && inputs.contains_key(y),
            _ => unreachable!(),
        };
        if stable {
            inputs.insert(dest, Input::Derived);
        }
    }
    inputs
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
        let stable = inputs(body, self.signature);
        let mut guards = Vec::new();
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            if let Op::Binary(op, a, b) = inst.op
                && let Some(positive) = conditions.get(inst.dest)
                && stable.contains_key(&a)
                && stable.contains_key(&b)
            {
                guards.push((op, a, b, positive, &inst.span));
            }
        }
        if guards.is_empty() && overlap.is_none() {
            return Err(error);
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
                    if !matches!(stable[&id], Input::Derived) {
                        solver.assert(x.ge(0));
                        solver.assert(x.le(Int::from_u64(usize::MAX as u64)));
                    }
                    x
                })
                .clone()
        };
        // These are mathematical equalities only. A subtraction in an
        // untaken branch must never imply its result is nonnegative.
        for inst in body.blocks.values().flat_map(|b| &b.instructions) {
            if !matches!(stable.get(&inst.dest), Some(Input::Derived)) {
                continue;
            }
            let value = match inst.op {
                Op::Copy(x) => term(x),
                Op::Binary(Binary::Add, x, y) => term(x) + term(y),
                Op::Binary(Binary::Sub, x, y) => term(x) - term(y),
                _ => unreachable!(),
            };
            solver.assert(term(inst.dest).eq(value));
        }
        for (op, a, b, positive, span) in guards {
            let (left, right) = (term(a), term(b));
            let predicate = match op {
                Binary::Lt => left.lt(&right),
                Binary::Le => left.le(&right),
                Binary::Gt => left.gt(&right),
                Binary::Ge => left.ge(&right),
                Binary::Eq => left.eq(&right),
                Binary::Ne => left.ne(&right),
                Binary::Add | Binary::Sub => unreachable!("Boolean condition"),
            };
            solver.assert(if positive { predicate } else { predicate.not() });
            error = error.related(span.clone(), format!("guard is {positive}"));
        }
        if let Some((view, write)) = overlap {
            solver.assert(write.overlaps(view, term));
            error
                .message
                .push_str(", cannot prove the byte ranges are disjoint");
        }
        let ms = self.remaining.saturating_sub(start.elapsed()).as_millis();
        let result = if ms == 0 {
            SatResult::Unknown
        } else {
            let mut params = Params::new();
            params.set_u32("timeout", ms.try_into().unwrap_or(u32::MAX));
            solver
                .set_params(&params)
                .map_err(|e| Error::new(error.span.clone(), e.to_string()))?;
            solver.check()
        };
        self.remaining = self.remaining.saturating_sub(start.elapsed());
        if self.trace {
            eprintln!(
                "borrow proof {} bytes {:?} {result:?} {:?}",
                self.signature.name,
                error.span,
                start.elapsed()
            );
        }
        match result {
            SatResult::Unsat => Ok(()),
            SatResult::Unknown => {
                error.message = "inconclusive safety check, cannot prove the borrow and access guards are disjoint within the function budget".into();
                Err(error)
            }
            SatResult::Sat => {
                // A model witnesses the displayed comparisons only. Other
                // path constraints and the values of calls are unknown.
                if let Some(model) = solver.get_model() {
                    let values = terms
                        .iter()
                        .filter_map(|(id, x)| {
                            let Input::Parameter(name) = stable[id] else {
                                return None;
                            };
                            Some(format!("{name} = {}", model.eval(x, true)?.as_u64()?))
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
    fn each_ordering_pair_agrees_with_a_finite_reference() {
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
                let error = compile(&src).err();
                assert_eq!(error.is_some(), conflict, "{src} {error:?}");
                if let Some(error) = error {
                    assert!(error.message.contains("guards overlap"), "{error:?}");
                }
            }
        }
    }

    #[test]
    fn a_budget_exhausted_before_the_query_cannot_authorize_a_write() {
        let program = compile(SAFE).unwrap();
        let mut proofs = Proofs {
            signature: &program.signatures[0],
            remaining: Duration::ZERO,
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
    }
}
