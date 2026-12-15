use crate::data::{Block, Body, LocalId, Op, Ty};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Timing {
    Always,
    OnError,
}

// A constructor establishes its tag statically. Follow the local copies
// inserted by lowering, stopping at a call or a control-flow join.
pub fn failure(body: &Body, block: &Block, mut result: LocalId) -> Option<bool> {
    if !matches!(body.locals[result].0, Ty::Result(..)) {
        return Some(false);
    }
    for inst in block.instructions.iter().rev() {
        if inst.dest != result {
            continue;
        }
        match inst.op {
            Op::Ok(_) => return Some(false),
            Op::Failure(_) => return Some(true),
            Op::Copy(src) if matches!(body.locals[src].0, Ty::Error(_)) => return Some(true),
            Op::Copy(src) | Op::Take(src) => result = src,
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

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
