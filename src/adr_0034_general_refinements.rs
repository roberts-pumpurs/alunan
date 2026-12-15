use crate::{
    data::Ty,
    diagnostic::{Error, Result},
    syntax::TypeName,
};

// Resolve { n: usize | n <= into.len() } to the position of 'into'.
// Operation and method signatures can use different parameter names.
pub fn read_bound(result: &mut TypeName, params: &[(String, Ty)]) -> Result<Option<usize>> {
    let Some(bound) = result.args.first_mut().and_then(|value| value.bound.take()) else {
        return Ok(None);
    };
    if let crate::syntax::Bound::Read(bound) = bound
        && result.name == "Result"
        && let [value, error] = result.args.as_slice()
        && value.name == "usize"
        && error.name == "ReadError"
        && bound.binder == bound.variable
        && bound.method == "len"
        && bound.buffer != bound.binder
        && let Some(index) = params
            .iter()
            .position(|(name, ty)| name == &bound.buffer && *ty == Ty::ByteArray)
    {
        return Ok(Some(index));
    }
    Err(Error::new(
        result.span.clone(),
        "expected a read count bounded by a mutable byte parameter, such as `{ n: usize | n <= into.len() }`",
    ))
}

use crate::data::{Body, Exit, LocalId, Op, Signature, Target};
use std::collections::{HashMap, HashSet};

// A successful guard establishes a fact about one immutable byte view.
// Re-executing a definition in a loop replaces that view, even at the same slot.
pub fn check(sig: &Signature, body: &Body, functions: &[Signature]) -> Result<()> {
    if !body
        .blocks
        .values()
        .flat_map(|b| &b.instructions)
        .any(|i| matches!(i.op, Op::CheckPredicate(..)))
    {
        return Ok(());
    }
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
    let mut incoming = HashMap::from([(body.entry, facts)]);
    let mut work = vec![body.entry];
    while let Some(id) = work.pop() {
        let block = &body.blocks[id];
        let mut facts = incoming[&id].clone();
        let mut guards = HashMap::<LocalId, (LocalId, usize, bool)>::new();
        for inst in &block.instructions {
            facts.retain(|(value, _)| *value != inst.dest);
            guards.remove(&inst.dest);
            match &inst.op {
                Op::CheckPredicate(arg, pred) if !facts.contains(&(*arg, *pred)) => {
                    let f = &functions[*pred];
                    return Err(Error::new(
                        inst.span.clone(),
                        format!("cannot prove {} for this argument on every path", f.name),
                    )
                    .related(f.span.clone(), "check this predicate before the call"));
                }
                Op::Call(Target::Function(call), args, _)
                    if args.len() == 1 && body.locals[inst.dest].0 == Ty::Bool =>
                {
                    guards.insert(inst.dest, (args[0], call.function, true));
                }
                Op::Not(src) => {
                    if let Some(&(arg, pred, positive)) = guards.get(src) {
                        guards.insert(inst.dest, (arg, pred, !positive));
                    }
                }
                Op::Copy(src) => {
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
            if let Some(old) = incoming.get_mut(&next) {
                let n = old.len();
                old.retain(|fact| out.contains(fact));
                if old.len() == n {
                    return;
                }
            } else {
                incoming.insert(next, out);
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
            Exit::Return(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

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
}
