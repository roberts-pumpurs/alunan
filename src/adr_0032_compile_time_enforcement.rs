//! Compact the checked graph once, before either execution path receives
//! it. No execution-time lookup table translates proof slots to frame slots.
use crate::{data::*, moves::ArrayInit};
use la_arena::ArenaMap;

pub fn erase(body: &mut Body, redundant: &std::collections::HashSet<LocalId>) {
    let mut removed = ArenaMap::new();
    let mut grants = ArenaMap::new();
    for group in body.held.groups() {
        removed.insert(group, ());
    }
    body.held = Default::default();
    body.cleanup_exits = vec![];
    body.binding_sites = ArenaMap::new();
    body.limit_sites = ArenaMap::new();
    body.directory_sites = ArenaMap::new();
    body.slice_parents = ArenaMap::new();
    body.success_enums = Default::default();
    body.event_loops = ArenaMap::new();
    for block in body.blocks.values_mut() {
        // A direct guard ends in a fresh, unnamed call temporary. Its
        // only use is this branch. Saved Booleans still need their value.
        if let Exit::Branch { test, yes, .. } = block.exit
            && redundant.contains(&test)
            && block.instructions.last().is_some_and(|i| i.dest == test)
        {
            block.exit = Exit::Jump(yes);
            block.instructions.pop();
            removed.insert(test, ());
        }
        block.instructions.retain_mut(|inst| match &mut inst.op {
            // Invalidation writes an existing counter, which remains live.
            Op::ForgetCounter => false,
            Op::Copy(dir) if matches!(body.locals[inst.dest].0, Ty::AppendDir(_)) => {
                grants.insert(inst.dest, *dir);
                removed.insert(inst.dest, ());
                false
            }
            Op::BorrowPlace(_)
            | Op::ForgetField(..)
            | Op::CheckDecrease(_)
            | Op::CheckProgress(_)
            | Op::CheckPredicate(..)
            | Op::BoundLiteral(_)
            | Op::BoundLength
            | Op::BoundCall(..)
            | Op::SnapshotLimit(_)
            | Op::AssumeLimit(..)
            | Op::CheckLimit(..)
            | Op::CheckRead(..)
            | Op::CheckEscape(..)
            | Op::CheckCallbackExit(_)
            | Op::ReserveRelease(_)
            | Op::EndGrant(_)
            | Op::EndAllocator(_)
            | Op::CheckLive(_) => {
                removed.insert(inst.dest, ());
                false
            }
            Op::OpenFile { pattern, .. } if redundant.contains(&inst.dest) => {
                *pattern = PathCheck::Proven;
                true
            }
            Op::Call(..) if redundant.contains(&inst.dest) => {
                inst.op = Op::Constant(1);
                true
            }
            Op::Call(_, _, bound) => {
                *bound = None;
                true
            }
            _ => true,
        });
    }
    if removed.iter().next().is_none() {
        return;
    }

    // Parameters and captures are the first locals. Their positions stay
    // fixed. Reindex all later uses, including handler environments.
    let mut remap = ArenaMap::new();
    for (old, local) in std::mem::take(&mut body.locals).iter() {
        if let Some(&dir) = grants.get(old) {
            remap.insert(old, remap[dir]);
        } else if removed.get(old).is_none() {
            // A shared selection keeps an immutable view. A mutable
            // selection needs the address of the original buffer header.
            let ty = match local.0 {
                Ty::SelectedStorage(view, crate::ownership::Access::Shared) => view.ty(),
                ty => ty,
            };
            remap.insert(old, body.locals.alloc(Local(ty)));
        }
    }
    let rename = |id: &mut LocalId| *id = remap[*id];
    for (view, &owner) in std::mem::take(&mut body.borrowed_buffers).iter() {
        body.borrowed_buffers.insert(remap[view], remap[owner]);
    }
    for installation in &mut body.installations {
        installation.captures.iter_mut().for_each(rename);
    }
    for block in body.blocks.values_mut() {
        for inst in &mut block.instructions {
            rename(&mut inst.dest);
            match &mut inst.op {
                Op::NoView
                | Op::Abort
                | Op::Comptime(..)
                | Op::Constant(_)
                | Op::Bytes(_)
                | Op::Failure(_)
                | Op::FixedArena(_)
                | Op::EmptyBuffer
                | Op::Array(ArrayInit::Fill(_), _) => {}
                Op::OpenArena(x)
                | Op::Reset(x)
                | Op::Array(ArrayInit::Copy(x), _)
                | Op::Copy(x)
                | Op::Take(x)
                | Op::IsMember(x, _)
                | Op::Inject(x, _)
                | Op::IsCase(x, _)
                | Op::EnumError(x, _)
                | Op::ScalarError(x, _)
                | Op::WrapError(x, _)
                | Op::UnwrapError(x, _)
                | Op::ReadSuccess(x)
                | Op::Payload(x)
                | Op::IsSome(x)
                | Op::Utf8(x)
                | Op::Utf8Offset(x)
                | Op::Utf8Incomplete(x)
                | Op::SetInfoExit(x, _)
                | Op::IsInfoExit(x, _)
                | Op::PanicCode(x)
                | Op::Len(x)
                | Op::MoveBuffer(x)
                | Op::BufferView(x)
                | Op::Clear(Place { local: x, .. })
                | Op::Convert(_, x)
                | Op::Not(x)
                | Op::LendFile(x)
                | Op::CloseFile(x, _)
                | Op::SyncFile(x, _)
                | Op::Read(x)
                | Op::Write(_, x)
                | Op::Ok(x)
                | Op::LendFields(x, _)
                | Op::FieldAddress(x, _)
                | Op::FieldView(x, _)
                | Op::Field(x, _)
                | Op::Part(x, _)
                | Op::ByteRef(x, ByteIndex::First)
                | Op::LoadRef(x) => rename(x),
                Op::OpenFile {
                    dir: x, path: y, ..
                }
                | Op::FileRead(x, None, y)
                | Op::FileAppend(x, y)
                | Op::FileAppendSome(x, y)
                | Op::Concat(x, y)
                | Op::Index(x, y)
                | Op::CheckedAdd(x, y)
                | Op::Bits(_, x, y)
                | Op::WrappingAdd(x, y)
                | Op::MatchesPath(x, y)
                | Op::FindText(x, y)
                | Op::GetByte(x, y)
                | Op::Binary(_, x, y)
                | Op::FloatBinary(_, x, y)
                | Op::Pair([x, y])
                | Op::Recovery([x, y])
                | Op::PairError([x, y], _)
                | Op::ByteRef(x, ByteIndex::At(y))
                | Op::StoreField(x, _, y)
                | Op::StoreRef(x, y)
                | Op::Free {
                    buffer: x,
                    allocator: y,
                } => {
                    rename(x);
                    rename(y);
                }
                Op::FileRead(x, Some(y), z)
                | Op::SliceText(x, y, z)
                | Op::Slice(x, y, z)
                | Op::Store(x, y, z) => {
                    rename(x);
                    rename(y);
                    rename(z);
                }
                Op::Swap(places) => {
                    for place in places {
                        rename(&mut place.local);
                    }
                }
                Op::Append {
                    buffer,
                    bytes,
                    allocator,
                } => {
                    rename(&mut buffer.local);
                    rename(bytes);
                    allocator.iter_mut().for_each(rename);
                }
                Op::Record(args)
                | Op::SliceLiteral(args)
                | Op::Rust(_, args)
                | Op::Call(_, args, _) => args.iter_mut().for_each(rename),
                Op::BorrowPlace(_)
                | Op::ForgetField(..)
                | Op::CheckDecrease(_)
                | Op::CheckProgress(_)
                | Op::CheckPredicate(..)
                | Op::BoundLiteral(_)
                | Op::BoundLength
                | Op::BoundCall(..)
                | Op::SnapshotLimit(_)
                | Op::AssumeLimit(..)
                | Op::CheckLimit(..)
                | Op::CheckRead(..)
                | Op::CheckEscape(..)
                | Op::CheckCallbackExit(_)
                | Op::ReserveRelease(_)
                | Op::EndGrant(_)
                | Op::EndAllocator(_)
                | Op::CheckLive(_)
                | Op::ForgetCounter => unreachable!("erased before compaction"),
            }
        }
        match &mut block.exit {
            Exit::Return(Some(x)) | Exit::Branch { test: x, .. } => rename(x),
            Exit::Propagate { result, dest, .. } => {
                rename(result);
                rename(dest);
            }
            Exit::Diverge | Exit::Jump(_) | Exit::Return(None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn static_erasure_keeps_the_same_frames_and_c_with_or_without_count_proofs() {
        let refined = include_str!("../tests/programs/erased-count.alu");
        let plain = refined
            .replacen(refined.lines().next().unwrap(), "", 1)
            .replace("AtMost(limit)", "usize")
            .replace("AtMost(8)", "usize");
        let checked = compile(refined).unwrap();
        let original = compile(&plain).unwrap();
        for (a, b) in checked.bodies.iter().zip(&original.bodies) {
            assert_eq!(a.locals.len(), b.locals.len());
        }
        assert_eq!(
            crate::adr_0039_native_backend::emit(&checked, refined).unwrap(),
            crate::adr_0039_native_backend::emit(&original, &plain).unwrap()
        );
        let invalid = refined.replace("take(8", "take(2");
        assert!(
            compile(&invalid)
                .err()
                .unwrap()
                .message
                .contains("count bound")
        );
    }
}
