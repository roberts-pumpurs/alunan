use crate::{
    data::*,
    diagnostic::{Error, Result},
};
use std::collections::{HashMap, HashSet};

// An owner arrives as a parameter, a fresh allocation or a move.
// Require the same owners on every incoming edge, including loop back edges.
pub fn check(
    body: &mut Body,
    sig: &Signature,
    signatures: &[Signature],
    services: &[crate::effects::Service],
    aliases: &crate::aliases::Aliases,
) -> Result<()> {
    let cleanup = |id: LocalId| {
        let ty = body.locals[id].0;
        if let Some(id) = ty.rust_owner() {
            format!("{}.release()", aliases.visibility.rust.owners[id.0].name)
        } else if ty.file_policy().is_some_and(|s| s.read_only) {
            "ReadFile.close".to_owned()
        } else if ty.owns_file() {
            "AppendFile.close".to_owned()
        } else if let Some(record) = ty.owned_record() {
            let decl = aliases.records.get(record);
            let name = &decl
                .fields
                .iter()
                .find(|f| f.ty.holds_buffer())
                .unwrap()
                .name;
            format!("releasing or transferring field `{name}` in {}", decl.name)
        } else {
            format!("{}.free", ty.storage().unwrap().name())
        }
    };
    let mut owners: HashMap<_, _> = body
        .blocks
        .values()
        .flat_map(|b| &b.instructions)
        .filter(|inst| body.locals[inst.dest].0.owns_resource())
        .map(|inst| (inst.dest, body.sites[inst.site].clone()))
        .collect();
    for block in body.blocks.values() {
        if let Exit::Propagate { dest, .. } = block.exit
            && body.locals[dest].0.owns_resource()
        {
            owners.insert(dest, body.sites[block.site].clone());
        }
    }
    let mut parameters = HashSet::new();
    for (i, (id, _)) in body
        .locals
        .iter()
        .skip(sig.captures.len())
        .take(sig.params.len())
        .enumerate()
    {
        if sig.owners.contains_key(&i) {
            parameters.insert(id);
            owners.insert(id, sig.span.clone());
        }
    }
    let handoff = |live: &HashSet<LocalId>, site: &Span| -> Result<()> {
        if let Some(id) = live.iter().min_by_key(|i| i.into_raw()) {
            return Err(Error::new(
                site.clone(),
                crate::adr_0046_never::handoff(body.locals[*id].0),
            )
            .related(
                owners[id].clone(),
                "owner acquired here, deferred cleanup cannot run after handoff",
            ));
        }
        Ok(())
    };
    let mut incoming = HashMap::from([(body.entry, parameters)]);
    let mut pending = vec![body.entry];
    while let Some(id) = pending.pop() {
        let block = &body.blocks[id];
        let mut live = incoming[&id].clone();
        if let Some(event) = body.event_loops.get_mut(id)
            && let Some(owner) = live.iter().min_by_key(|i| i.into_raw())
        {
            event.owner = Some((*owner, owners[owner].clone()));
        }
        // Every split is straight-line. The record's obligation ends
        // once each owned field has become a separate live owner.
        let mut extracted = HashMap::<LocalId, HashSet<usize>>::new();
        for inst in &block.instructions {
            let check_use = |buffer: LocalId| -> Result<()> {
                if let Some(origin) = owners.get(&buffer)
                    && !live.contains(&buffer)
                {
                    return Err(Error::new(
                        body.sites[inst.site].clone(),
                        if body.locals[buffer].0.rust_owner().is_some() {
                            "use of a released or moved Rust owner"
                        } else if body.locals[buffer].0.owns_file() {
                            "use of a closed or moved file"
                        } else {
                            "use of a released buffer or moved buffer"
                        },
                    )
                    .related(origin.clone(), "ownership acquired here"));
                }
                Ok(())
            };
            match &inst.op {
                Op::EndGrant(grant) => {
                    if let Some(owner) = live
                        .iter()
                        .copied()
                        .filter(|&id| {
                            body.locals[id]
                                .0
                                .file_scopes()
                                .any(|s| s.grant == Some(*grant))
                        })
                        .min_by_key(|i| i.into_raw())
                    {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "end of grant scope requires AppendFile.close",
                        )
                        .related(owners[&owner].clone(), "file acquired in this scope"));
                    }
                }
                Op::EndAllocator(brand) => {
                    if let Some(owner) = live
                        .iter()
                        .copied()
                        .filter(|&id| {
                            crate::identity::parameters(body.locals[id].0).any(|i| i == *brand)
                        })
                        .min_by_key(|id| id.into_raw())
                    {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            format!("end of allocator scope requires {}", cleanup(owner)),
                        )
                        .related(owners[&owner].clone(), "owner acquired in this scope"));
                    }
                }
                Op::Record(fields) => {
                    for &value in fields {
                        if body.locals[value].0.owns_resource() && !live.remove(&value) {
                            return Err(Error::new(
                                body.sites[inst.site].clone(),
                                "a struct field requires a live buffer owner",
                            ));
                        }
                    }
                }
                Op::Field(src, index) if body.locals[inst.dest].0.owns_resource() => {
                    check_use(*src)?;
                    let record = body.locals[*src].0.record().unwrap();
                    let fields = extracted.entry(*src).or_default();
                    if !fields.insert(*index) {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "field already moved",
                        ));
                    }
                    if fields.len()
                        == aliases
                            .records
                            .get(record)
                            .fields
                            .iter()
                            .filter(|f| f.ty.owns_resource())
                            .count()
                    {
                        live.remove(src);
                    }
                }
                Op::Copy(src) | Op::Payload(src) | Op::UnwrapError(src, 0)
                    if matches!(body.locals[inst.dest].0, Ty::Receiver(..) | Ty::SelfRef(..)) =>
                {
                    check_use(*src)?
                }
                Op::ReadSuccess(src) => check_use(*src)?,
                Op::UnwrapError(src, 0) if body.locals[*src].0.finish_recovery() => {
                    check_use(*src)?
                }
                Op::UnwrapError(src, 1) if !body.locals[*src].0.finish_recovery() => {
                    check_use(*src)?
                }
                Op::PairError(fields, _) => {
                    for &src in fields {
                        check_use(src)?;
                    }
                    for &src in fields {
                        if body.locals[src].0.owns_resource() && !live.remove(&src) {
                            return Err(Error::new(
                                body.sites[inst.site].clone(),
                                "cannot transfer a borrowed buffer",
                            ));
                        }
                    }
                }
                Op::Recovery([src, _])
                | Op::Take(src)
                | Op::Copy(src)
                | Op::Payload(src)
                | Op::Ok(src)
                | Op::WrapError(src, _)
                | Op::UnwrapError(src, _)
                    if body.locals[*src].0.owns_resource() =>
                {
                    check_use(*src)?;
                    if !matches!(body.locals[inst.dest].0, Ty::BorrowedError(_))
                        && !live.remove(src)
                    {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "cannot transfer a borrowed buffer",
                        ));
                    }
                }
                Op::Swap([a, b]) => {
                    check_use(a.local)?;
                    check_use(b.local)?;
                }
                Op::CloseFile(file, _) => {
                    check_use(*file)?;
                    if !live.remove(file) {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "cannot close a borrowed file",
                        ));
                    }
                }
                Op::LendFile(buffer)
                | Op::FileRead(buffer, ..)
                | Op::FileAppend(buffer, _)
                | Op::FileAppendSome(buffer, _)
                | Op::SyncFile(buffer, _)
                | Op::CheckLive(buffer)
                | Op::Store(buffer, ..)
                | Op::Append {
                    buffer: crate::data::Place { local: buffer, .. },
                    ..
                }
                | Op::FieldAddress(buffer, _)
                | Op::FieldView(buffer, _)
                | Op::BufferView(buffer)
                | Op::Clear(crate::data::Place { local: buffer, .. }) => check_use(*buffer)?,
                Op::Rust(operation, args) => {
                    use crate::adr_0092_binding_generation::Operation;
                    for &arg in args {
                        check_use(arg)?;
                    }
                    let consumes = match operation {
                        Operation::Release(_) => true,
                        Operation::Visit { .. } => false,
                        Operation::Invoke(i) => aliases.visibility.rust.calls[*i]
                            .native
                            .as_ref()
                            .unwrap()
                            .signature
                            .consumes(),
                    };
                    if consumes && !live.remove(&args[0]) {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "expected a live Rust owner",
                        ));
                    }
                }
                Op::Call(target, args, _) => {
                    for &arg in args {
                        check_use(arg)?;
                    }
                    if let Some(callee) = target.signature(signatures, services) {
                        for i in callee.owners.keys() {
                            if !live.remove(&args[*i]) {
                                return Err(Error::new(
                                    body.sites[inst.site].clone(),
                                    "cannot transfer a borrowed buffer",
                                ));
                            }
                        }
                    }
                    // Consuming arguments now belong to the callee. Direct
                    // abort is a separate operation and ends the process.
                    if body.locals[inst.dest].0 == Ty::Never {
                        handoff(&live, &body.sites[inst.site])?;
                    }
                }
                Op::MoveBuffer(src) => {
                    check_use(*src)?;
                    if !live.remove(src) {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "cannot transfer a borrowed buffer",
                        ));
                    }
                }
                Op::CheckCallbackExit(releases) => {
                    for &buffer in releases {
                        check_use(buffer)?;
                    }
                    if let Some(buffer) = live
                        .iter()
                        .filter(|b| !releases.contains(b))
                        .min_by_key(|i| i.into_raw())
                    {
                        let mut error = Error::new(
                            body.sites[inst.site].clone(),
                            format!(
                                "a callback can raise before {}, schedule cleanup before the call",
                                cleanup(*buffer)
                            ),
                        )
                        .related(owners[buffer].clone(), "owner acquired here");
                        if let Some(release) = later_release(body, *buffer, &body.sites[inst.site])
                        {
                            error = error.related(
                                body.sites[release.site].clone(),
                                "a raise skips this release",
                            );
                        }
                        return Err(error);
                    }
                }
                Op::ReserveRelease(buffer) | Op::Free { buffer, .. } => {
                    if !owners.contains_key(buffer) {
                        return Err(Error::new(
                            body.sites[inst.site].clone(),
                            "cannot free a borrowed buffer",
                        ));
                    }
                    check_use(*buffer)?;
                    if matches!(inst.op, Op::Free { .. }) {
                        live.remove(buffer);
                    }
                }
                _ => {}
            }
            if body.locals[inst.dest].0.owns_resource() && !live.insert(inst.dest) {
                return Err(Error::new(
                    body.sites[inst.site].clone(),
                    "cannot overwrite an outstanding owner",
                ));
            }
        }
        if let Exit::Return(Some(value)) = block.exit
            && body.locals[value].0.owns_resource()
            && !live.remove(&value)
        {
            return Err(Error::new(
                body.sites[block.site].clone(),
                "return requires a live buffer owner",
            ));
        }
        let mut edge = |next: BlockId, live: &HashSet<LocalId>| -> Result<()> {
            if let Some(old) = incoming.get(&next) {
                if let Some(buffer) = old.symmetric_difference(live).min_by_key(|i| i.into_raw()) {
                    return Err(Error::new(
                        body.sites[block.site].clone(),
                        if body.locals[*buffer].0.rust_owner().is_some() {
                            "Rust ownership differs across paths"
                        } else if body.locals[*buffer].0.owns_file() {
                            "file ownership differs across paths"
                        } else {
                            "buffer ownership differs across paths"
                        },
                    )
                    .related(
                        owners[buffer].clone(),
                        if body.locals[*buffer].0.owns_file() {
                            "close the file on every path".to_owned()
                        } else if body.locals[*buffer].0.owned_record().is_some()
                            || body.locals[*buffer].0.rust_owner().is_some()
                        {
                            format!("each path requires {}", cleanup(*buffer))
                        } else {
                            format!(
                                "release the buffer on every path with {} or transfer it",
                                cleanup(*buffer)
                            )
                        },
                    ));
                }
            } else {
                incoming.insert(next, live.clone());
                pending.push(next);
            }
            Ok(())
        };
        match block.exit {
            Exit::Jump(next) => edge(next, &live)?,
            Exit::Branch { yes, no, .. } => {
                edge(yes, &live)?;
                edge(no, &live)?;
            }
            Exit::Propagate {
                result,
                dest,
                success,
                failure,
            } => {
                // Keep the failed Result until the return or attempt consumes
                // it. Only the success edge transfers ownership to the payload.
                edge(failure, &live)?;
                if body.locals[result].0.owns_resource() && !live.remove(&result) {
                    return Err(Error::new(
                        body.sites[block.site].clone(),
                        "missing owned Result",
                    ));
                }
                if body.locals[dest].0.owns_resource() {
                    live.insert(dest);
                }
                edge(success, &live)?;
            }
            Exit::Diverge => {}
            Exit::Return(_) => {
                if let Some(id) = live.iter().min_by_key(|i| i.into_raw()) {
                    let mut error = Error::new(
                        body.sites[block.site].clone(),
                        format!("owner may leave scope without {}", cleanup(*id)),
                    )
                    .related(owners[id].clone(), "owner created here");
                    if let Some(release) = later_release(body, *id, &body.sites[block.site]) {
                        error = error.related(
                            body.sites[release.site].clone(),
                            "this exit can skip the later release",
                        );
                    }
                    return Err(error);
                }
            }
        }
    }
    Ok(())
}

fn later_release<'a>(body: &'a Body, buffer: LocalId, site: &Span) -> Option<&'a Instruction> {
    body.blocks
        .values()
        .flat_map(|b| &b.instructions)
        .filter(|i| {
            body.sites[i.site].start > site.start
                && matches!(i.op, Op::Free { buffer: b, .. } | Op::CloseFile(b,_) if b == buffer)
        })
        .min_by_key(|i| body.sites[i.site].start)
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

#[cfg(test)]
mod consuming_calls {
    use crate::compiler::compile;

    #[test]
    fn caller_and_callee_must_each_account_for_the_owner() {
        let src = include_str!("../tests/programs/move-buffer.alu");
        compile(&src.replace("let message =", "let message: Buffer<A> =")).unwrap();
        for (bad, reason) in [
            (
                include_str!("../tests/programs/move-borrowed.alu").to_owned(),
                "transfer a borrowed buffer",
            ),
            (src.replace("send(move message", "send(message"), "use move"),
            (
                src.replace(
                    "send(move message",
                    "discard source.len(); send(move message",
                ),
                "moved buffer",
            ),
            (
                src.replace(
                    "send(move message, alloc)?;",
                    "send(move message, alloc)?; discard message.len();",
                ),
                "moved buffer",
            ),
            (
                src.replace("defer Buffer.free(move message, alloc);", ""),
                "without Buffer.free",
            ),
            (
                src.replace(
                    "let message =",
                    "defer Buffer.free(move source, alloc); let message =",
                ),
                "reserved by defer",
            ),
            (
                src.replace("let message =", "let old = source.bytes(); let message =")
                    .replace("send(move message", "discard old.len(); send(move message"),
                "invalidate borrowed bytes",
            ),
            (
                src.replace(
                    "send(move message",
                    "let old = message.bytes(); send(move message",
                )
                .replace(
                    "send(move message, alloc)?;",
                    "send(move message, alloc)?; discard old.len();",
                ),
                "invalidate borrowed bytes",
            ),
        ] {
            let err = compile(&bad).err().unwrap();
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }
}

#[cfg(test)]
mod owned_results {
    use crate::compiler::compile;

    #[test]
    fn success_payload_cannot_be_dropped_or_freed_twice() {
        let src = include_str!("../tests/programs/owned-result.alu");
        for (bad, reason) in [
            (
                include_str!("../tests/programs/owned-wildcard.alu").to_owned(),
                "discard a buffer owner",
            ),
            (
                src.replace(
                    "    let data =",
                    "    discard build(alloc, valid); let data =",
                ),
                "cannot discard an owner",
            ),
            (
                src.replace(
                    "    let data =",
                    "    let unused = build(alloc, valid); let data =",
                ),
                "without Buffer.free",
            ),
            (
                src.replace("defer Buffer.free(move data, alloc);", ""),
                "without Buffer.free",
            ),
            (src.replace("errdefer", "defer"), "reserved by defer"),
            (src.replace("Ok(move buffer)", "Ok(buffer)"), "cannot copy"),
            (
                src.replace(
                    "Ok(move buffer)",
                    "let saved = Ok(move buffer); Buffer.free(move buffer, alloc); move saved",
                )
                .replace("let saved =", "let saved: Result<Buffer<A>, BuildError> ="),
                "moved buffer",
            ),
        ] {
            let err = compile(&bad).err().unwrap();
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }
    #[test]
    fn result_transfer_keeps_the_owner_live_until_all_arguments_finish() {
        let src = r#"
            fn dispose<A>(work: Result<Buffer<A>, BoundsError>, n: usize,
                          alloc: &mut Allocator<A>) -> Unit needs Free<A> {
                match move work {
                    Ok(b) => Buffer.free(move b, alloc),
                    Err(_) => (),
                }
            }

            fn run<X>(alloc: &mut Allocator<X>, n: usize) -> Result<Unit, Overflow> needs Free<X> {
                let b: Buffer<X> = Buffer.empty();
                dispose(Ok(move b), checkedAdd(n, 1)?, alloc);
                Ok(())
            }
        "#;
        let err = compile(src).err().unwrap();
        assert!(err.message.contains("without Buffer.free"), "{err:?}");
        compile(
            &src.replace("let b:", "let next = checkedAdd(n, 1)?; let b:")
                .replace("Ok(move b), checkedAdd(n, 1)?", "Ok(move b), next"),
        )
        .unwrap();
    }
}

#[cfg(test)]
mod owned_remainder {
    use crate::compiler::compile;

    #[test]
    fn a_fallible_initializer_cannot_strand_an_earlier_field() {
        let code = "
            struct Row<A> { data: Buffer<A>, n: usize }
            fn test<A>(alloc: &mut Allocator<A>, n: usize) -> Result<Unit, Overflow> needs Free<A> {
                let b: Buffer<A> = Buffer.empty();
                let row = Row { data: move b, n: checkedAdd(n,1)? };
                let { data, ..rest } = move row;
                Buffer.free(move data,alloc);
                Ok(())
            }";
        let err = compile(code).err().unwrap();
        assert!(err.message.contains("without Buffer.free"), "{err:?}");
        compile(
            &code
                .replace("let b:", "let next = checkedAdd(n,1)?; let b:")
                .replace("n: checkedAdd(n,1)?", "n: next"),
        )
        .unwrap();
    }
}

#[cfg(test)]
mod callback_owner {
    use crate::compiler::compile;
    const SOURCE: &str = include_str!("../tests/programs/callback-owner.alu");

    #[test]
    fn release_is_required_after_acquisition_and_before_output_propagation() {
        let lost = include_str!("../tests/programs/callback-owner-lost.alu");
        let err = compile(lost).err().unwrap();
        assert_eq!(&lost[err.span.clone()], "Ok(())");
        assert!(err.message.contains("without String.free"));
        let close = "close(move text, pool);";
        for (src, why) in [
            (SOURCE.replace(close, ""), "without String.free"),
            (SOURCE.replace(close, "close(move text, pool); close(move text, pool);"), "moved buffer"),
            (SOURCE.replace(close, "let old = text.asStr(); close(move text, pool); discard Stdout.line(bytes(old));"), "invalidate borrowed bytes"),
            (SOURCE.replace("let original = open(pool)?;", "discard open(pool)?;"), "cannot discard an owner"),
            (SOURCE.replace("let text = step(move original);", "let text = step(move original); discard Stdout.line(bytes(original.asStr()));"), "moved buffer"),
            (SOURCE.replace("let status = Stdout.line(bytes(text.asStr()));", "Stdout.line(bytes(text.asStr()))?; let status = Stdout.line(b\"\");"), "without String.free"),
            (SOURCE.replace("Alloc<A>, Free<A>, Stdout", "Alloc<A>, Stdout"), "release requires Free<A>"),
            (SOURCE.replace("step: fn(String<S>) -> String<S>", "step: fn(String<S>) -> String<S> needs F").replace("F: NoRaise", "F"), "F: NoRaise"),
            (SOURCE.replace("fn release<X>(text: String<X>", "fn release<X>(text: &mut String<X>"), "does not match"),
        ] {
            let err = compile(&src).err().unwrap_or_else(|| panic!("accepted {src}"));
            assert!(err.message.contains(why), "{err:?} expected {why}");
        }
    }

    #[test]
    fn callback_results_keep_the_allocators_of_the_selected_inputs() {
        let src = "
            fn choose<B, A>(first: &mut Allocator<A>, second: &mut Allocator<B>) -> String<B> {
                let s: String<B> = String.empty();
                move s
            }
            fn forward<Y, X>(a: &mut Allocator<X>, b: &mut Allocator<Y>,
                f: fn(&mut Allocator<X>, &mut Allocator<Y>) -> String<Y>) -> String<Y> {
                f(a, b)
            }
            fn useBoth<P, Q>(p: &mut Allocator<P>, q: &mut Allocator<Q>) -> Unit needs Free<Q> {
                let text = forward(p, q, choose);
                String.free(move text, q);
            }";
        compile(src).unwrap();
        for (old, new, why) in [
            (
                "String<Y>) -> String<Y>",
                "String<X>) -> String<X>",
                "does not match",
            ),
            (
                "String<Y>) -> String<Y>",
                "String<Y>) -> String<X>",
                "expected X, found Y",
            ),
            ("move text, q", "move text, p", "expected Q, found P"),
        ] {
            let err = compile(&src.replace(old, new)).err().unwrap();
            assert!(err.message.contains(why), "{err:?} expected {why}");
        }
    }
}

#[cfg(test)]
mod model;
