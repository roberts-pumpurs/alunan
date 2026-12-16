use crate::data::{Body, LocalId, Op, Ty};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Timing {
    Always,
    OnError,
}

// Result bindings cannot be reassigned. Branches may define the same
// destination, so all of its definitions must agree on the tag.
pub fn failure(body: &Body, result: LocalId) -> Option<bool> {
    use std::collections::{HashMap, HashSet};
    if !matches!(body.locals[result].0, Ty::Result(..)) {
        return Some(false);
    }
    let mut defs = HashMap::new();
    for inst in body.blocks.values().flat_map(|b| &b.instructions) {
        if matches!(body.locals[inst.dest].0, Ty::Result(..)) {
            defs.entry(inst.dest)
                .or_insert_with(Vec::new)
                .push(&inst.op);
        }
    }
    let mut pending = vec![result];
    let mut visited = HashSet::new();
    let mut tag = None;
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            continue;
        }
        for op in defs.get(&id)? {
            let failed = match **op {
                Op::Ok(_) => false,
                Op::Take(src) if matches!(body.locals[src].0, Ty::RecoveryPair(..)) => true,
                Op::Failure(_) | Op::ScalarError(..) | Op::PairError(..) | Op::Recovery(_) => true,
                Op::WrapError(src, _) | Op::Copy(src)
                    if matches!(body.locals[src].0, Ty::Error(_)) =>
                {
                    true
                }
                Op::Copy(src) | Op::Take(src) | Op::WrapError(src, _) => {
                    pending.push(src);
                    continue;
                }
                _ => return None,
            };
            if tag.replace(failed).is_some_and(|old| old != failed) {
                return None;
            }
        }
    }
    tag
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn errdefer_follows_known_tags_across_unrelated_branches() {
        let src = include_str!("../tests/programs/errdefer-join.alu");
        let before = src.find("let result =").unwrap();
        let after = src.find("move result").unwrap();
        let src = format!(
            "{}let result = Ok(move buffer); if short {{ discard 0; }} {}",
            &src[..before],
            &src[after..]
        );
        compile(&src).unwrap();
    }

    #[test]
    fn errdefer_requires_a_live_owner_and_a_release_on_success() {
        let leak = include_str!("../tests/programs/errdefer-leak.alu");
        let good = leak.replace("Ok(())", "Buffer.free(move b, alloc); Ok(())");
        compile(&good).unwrap();
        let move_out = leak.replace(
            "Ok(())",
            "let next = move b; Buffer.free(move next, alloc); Ok(())",
        );
        compile(&move_out).unwrap();
        let release = "errdefer Buffer.free(move b, alloc);";
        for (src, reason) in [
            (leak.to_string(), "without Buffer.free"),
            (
                good.replace(release, &format!("if true {{ {release} }}")),
                "directly inside",
            ),
            (
                good.replace(release, &format!("{release} {release}")),
                "reserved",
            ),
            (
                good.replace(release, "errdefer File.close(move b, alloc);"),
                "infallible",
            ),
            (
                good.replace(release, &format!("Buffer.free(move b, alloc); {release}")),
                "released buffer",
            ),
            (
                good.replace(release, &format!("{release} let next = move b;")),
                "moved buffer",
            ),
            (good.replace("Free<A>", "Alloc<A>"), "duplicate effect"),
            (good.replace(", Free<A>", ""), "requires Free"),
        ] {
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }

    #[test]
    fn errdefer_rejects_a_transfer_before_another_fallible_operation() {
        let src = include_str!("../tests/programs/errdefer-leak.alu");
        let bad = src.replace("Ok(())","let other = move b; discard appendGrowing(&mut other, b\"x\", alloc)?; Buffer.free(move other, alloc); Ok(())").replace("let other", "let mut other");
        let err = compile(&bad).err().unwrap();
        assert_eq!(&bad[err.span], "Buffer.free(move b, alloc)");
        assert!(err.message.contains("moved buffer"));
    }
}
