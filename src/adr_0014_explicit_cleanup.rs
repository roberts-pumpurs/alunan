use crate::{
    data::*,
    diagnostic::{Error, Result},
};
use std::collections::{HashMap, HashSet};

// A local owner is live between Buffer.empty and its unique release.
// Require the same owners on every incoming edge, including loop back edges.
pub fn check(body: &Body) -> Result<()> {
    let owners: HashMap<_, _> = body
        .blocks
        .values()
        .flat_map(|b| &b.instructions)
        .filter(|inst| matches!(inst.op, Op::EmptyBuffer))
        .map(|inst| (inst.dest, inst.span.clone()))
        .collect();
    let mut incoming = HashMap::from([(body.entry, HashSet::new())]);
    let mut pending = vec![body.entry];
    while let Some(id) = pending.pop() {
        let block = &body.blocks[id];
        let mut live = incoming[&id].clone();
        for inst in &block.instructions {
            let check_use = |buffer: LocalId| -> Result<()> {
                if let Some(origin) = owners.get(&buffer)
                    && !live.contains(&buffer)
                {
                    return Err(Error::new(inst.span.clone(), "use of a released buffer")
                        .related(origin.clone(), "buffer created here"));
                }
                Ok(())
            };
            match &inst.op {
                Op::EmptyBuffer => {
                    live.insert(inst.dest);
                }
                Op::CheckLive(buffer)
                | Op::Append { buffer, .. }
                | Op::BufferView(buffer)
                | Op::Clear(buffer) => check_use(*buffer)?,
                Op::Call(_, args, _) => {
                    for &arg in args {
                        check_use(arg)?;
                    }
                }
                Op::Free { buffer, .. } => {
                    if !owners.contains_key(buffer) {
                        return Err(Error::new(
                            inst.span.clone(),
                            "cannot free a borrowed buffer",
                        ));
                    }
                    check_use(*buffer)?;
                    live.remove(buffer);
                }
                _ => {}
            }
        }
        let mut edge = |next: BlockId| -> Result<()> {
            if let Some(old) = incoming.get(&next) {
                if let Some(buffer) = old.symmetric_difference(&live).min_by_key(|i| i.into_raw()) {
                    return Err(Error::new(
                        block.span.clone(),
                        "buffer ownership differs across paths",
                    )
                    .related(owners[buffer].clone(), "release the buffer on every path"));
                }
            } else {
                incoming.insert(next, live.clone());
                pending.push(next);
            }
            Ok(())
        };
        match block.exit {
            Exit::Jump(next) => edge(next)?,
            Exit::Branch { yes, no, .. } => {
                edge(yes)?;
                edge(no)?;
            }
            Exit::Propagate {
                success, failure, ..
            } => {
                edge(failure)?;
                edge(success)?;
            }
            Exit::Return(_) => {
                if let Some(id) = live.iter().min_by_key(|i| i.into_raw()) {
                    return Err(Error::new(
                        block.span.clone(),
                        "buffer may leave scope without Buffer.free",
                    )
                    .related(owners[id].clone(), "owner created here"));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    fn program(body: &str) -> String {
        format!(
            "fn test<A>(part: Bytes, a: &mut Allocator<A>) -> Result<Unit, OutOfMemory>
            needs Alloc<A>, Free<A> {{
            let mut b: Buffer<A> = Buffer.empty();
            {body}
            Ok(())
        }}"
        )
    }

    fn reject(body: &str, message: &str) {
        let Err(err) = compile(&program(body)) else {
            panic!("accepted {body}")
        };
        assert!(
            err.message.contains(message),
            "expected {message}, got {err:?}"
        );
    }

    #[test]
    fn every_return_including_propagation_must_consume_the_buffer() {
        reject("", "without Buffer.free");
        reject(
            "if part.len() > 0 { return Ok(()); } Buffer.free(move b, a);",
            "without Buffer.free",
        );
        reject(
            "appendGrowing(&mut b, part, a)?; Buffer.free(move b, a);",
            "without Buffer.free",
        );
        compile(&program(
            "if part.len() > 0 { Buffer.free(move b, a); return Ok(()); } Buffer.free(move b, a);",
        ))
        .unwrap();
        compile(&program(
            "defer Buffer.free(move b, a); appendGrowing(&mut b, part, a)?;",
        ))
        .unwrap();
    }

    #[test]
    fn a_release_consumes_the_owner_and_a_deferred_move_cannot_be_cancelled() {
        reject("Buffer.free(b, a);", "explicit move");
        reject("Buffer.free(move b, a); b.clear();", "released buffer");
        reject(
            "Buffer.free(move b, a); Buffer.free(move b, a);",
            "released buffer",
        );
        reject(
            "defer Buffer.free(move b, a); Buffer.free(move b, a);",
            "reserved by defer",
        );
        reject(
            "defer Buffer.free(move b, a); defer Buffer.free(move b, a);",
            "reserved by defer",
        );
        reject(
            "defer Buffer.free(move b, a); let other = b;",
            "cannot copy",
        );
        reject(
            "defer Buffer.free(move b, a); discard appendGrowing(&mut b, b.bytes(), a);",
            "already borrowed",
        );
        reject(
            "defer Buffer.free(move b, a); let view = b.bytes(); b.clear(); discard view.len();",
            "borrowed bytes",
        );
        let err = compile(
            "fn bad<A>(b: &mut Buffer<A>, a: &mut Allocator<A>) -> Unit needs Free<A> {
            Buffer.free(move b, a);
        }",
        )
        .err()
        .unwrap();
        assert!(err.message.contains("cannot free a borrowed buffer"));
    }

    #[test]
    fn a_view_stays_live_through_the_last_argument() {
        let source = program("defer Buffer.free(move b, a); useBoth(b.bytes(), b.clear());")
            + "fn useBoth(part: Bytes, value: Unit) -> Unit {}";
        let err = compile(&source).err().unwrap();
        assert!(err.message.contains("already borrowed"));
    }
}
