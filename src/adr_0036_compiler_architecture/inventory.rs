//! Each operation and exit has a source witness. The exhaustive matches
//! require a witness when the graph gains a variant. Compare source sites
//! because erasure renumbers locals.
use super::{Body, Exit, Op, compile_observed};
use crate::explicit::sources::Sources;
use std::collections::{BTreeMap, BTreeSet};

macro_rules! witnesses {
    ($ty:ident, $($file:literal => [$($kind:ident),+ $(,)?]),+ $(,)?) => {
        impl $ty {
            fn name(&self) -> &'static str {
                match self { $($(Self::$kind { .. } => stringify!($kind),)+)+ }
            }
            const CASES: &'static [(&'static str, &'static [&'static str])] = &[
                $(($file, &[$(stringify!($kind)),+]),)+
            ];
        }
    };
}

witnesses!(Op,
    "examples/rust-checksum/src/main.alu" => [Rust],
    "tests/programs/unsigned-bits.alu" => [Bits, Convert],
    "tests/sync-file.alu" => [SyncFile, FileAppendSome],
    "tests/read-file.alu" => [FileRead],
    "tests/programs/comptime.alu" => [Comptime],
    "tests/programs/handler-cleanup.alu" => [
        Abort, Constant, Bytes, Copy, CheckLive, CheckCallbackExit, ReserveRelease,
        Array, Store, Slice, Call, Write, Failure, Ok,
    ],
    "tests/programs/branch-owner.alu" => [CheckEscape, MoveBuffer, BufferView, Free],
    "tests/programs/arena-swap.alu" => [FixedArena, OpenArena, EndAllocator, Reset, EmptyBuffer, Swap, Append],
    "tests/programs/grant-transfer.alu" => [
        Take, IsCase, Payload, EndGrant, Record, Field, LendFile, FileAppend, OpenFile, CloseFile,
    ],
    "tests/programs/borrow-rest.alu" => [BorrowPlace, LendFields, StoreField, ForgetField],
    "tests/programs/selected-storage-append.alu" => [FieldAddress, FieldView, Clear],
    "tests/programs/byte-swap.alu" => [ByteRef, LoadRef, StoreRef],
    "tests/programs/split-result-named.alu" => [Pair, Part, BoundLength, AssumeLimit, CheckLimit],
    "tests/programs/recovery-storage.alu" => [Recovery],
    "tests/programs/recovery-value.alu" => [ReadSuccess],
    "tests/programs/buffer-pair-finish.alu" => [Concat, SliceLiteral, WrapError, PairError, UnwrapError],
    "tests/programs/text-search.alu" => [NoView, IsSome, SliceText, FindText, Len],
    "tests/programs/utf8.alu" => [Utf8, Utf8Offset, Utf8Incomplete, Read],
    "tests/programs/checked-open.alu" => [MatchesPath, CheckPredicate],
    "tests/programs/count-bounds.alu" => [CheckRead, SnapshotLimit, Index],
    "tests/programs/literal-bound.alu" => [BoundLiteral, BoundCall],
    "tests/programs/loop-progress.alu" => [CheckProgress],
    "tests/programs/mutual-tail.alu" => [CheckDecrease],
    "tests/programs/checked-offsets.alu" => [CheckedAdd, WrappingAdd, GetByte],
    "tests/programs/float-union.alu" => [Inject, IsMember, FloatBinary],
    "tests/programs/error-group.alu" => [ScalarError],
    "tests/programs/enum-cause.alu" => [EnumError],
    "tests/programs/info-exits.alu" => [PanicCode, SetInfoExit, IsInfoExit],
    "examples/capture.alu" => [ForgetCounter],
    "examples/grep.alu" => [Not, Binary],
);

witnesses!(Exit,
    "tests/programs/handler-cleanup.alu" => [Diverge, Propagate],
    "tests/programs/branch-owner.alu" => [Return, Branch, Jump],
);

type Sites = BTreeMap<&'static str, BTreeSet<(usize, usize, usize)>>;

fn record(index: usize, body: &Body, sites: &mut Sites) {
    for block in body.blocks.values() {
        for inst in &block.instructions {
            let span = &body.sites[inst.site];
            sites
                .entry(inst.op.name())
                .or_default()
                .insert((index, span.start, span.end));
        }
        let span = &body.sites[block.site];
        sites
            .entry(block.exit.name())
            .or_default()
            .insert((index, span.start, span.end));
    }
}

#[test]
fn ownership_model_inventory_checks_source_sites_across_erasure() {
    let erased = [
        "BorrowPlace",
        "ForgetField",
        "EndAllocator",
        "EndGrant",
        "CheckLive",
        "ReserveRelease",
        "CheckCallbackExit",
        "CheckEscape",
        "ForgetCounter",
        "CheckRead",
        "SnapshotLimit",
        "BoundLiteral",
        "BoundLength",
        "BoundCall",
        "AssumeLimit",
        "CheckLimit",
        "CheckDecrease",
        "CheckProgress",
        "CheckPredicate",
    ];
    for &(path, kinds) in Op::CASES.iter().chain(Exit::CASES) {
        let root = crate::adr_0068_packages::Root {
            file: path.into(),
            package: Default::default(),
            binary: Some("inventory".into()),
        };
        let loaded = if kinds.contains(&"Rust") {
            let file = root.file.canonicalize().unwrap();
            let graph = crate::adr_0068_packages::Graph::at(&file).unwrap();
            let roots = graph
                .select(false, None, Some("rust-checksum"), true)
                .unwrap();
            let resolution = graph.resolve(&roots, true, None).unwrap().rust;
            Sources::load_root(&roots[0], Some(&graph), Some(&resolution[&file].selection)).unwrap()
        } else {
            Sources::load_root(&root, None, None).unwrap()
        };
        let mut before = Sites::new();
        let program = compile_observed(
            loaded.declarations,
            loaded.visibility,
            false,
            None,
            None,
            |index, body| record(index, body, &mut before),
        )
        .unwrap();
        let mut after = Sites::new();
        for (index, body) in program.bodies.iter().enumerate() {
            record(index, body, &mut after);
        }
        for kind in erased {
            assert!(!after.contains_key(kind), "{path} kept {kind}");
        }
        for &kind in kinds {
            let sites = before
                .get(kind)
                .unwrap_or_else(|| panic!("{path} did not emit {kind}"));
            if !erased.contains(&kind) {
                let expected = if kind == "Comptime" {
                    assert!(!after.contains_key(kind));
                    "Constant"
                } else {
                    kind
                };
                let kept = after
                    .get(expected)
                    .unwrap_or_else(|| panic!("{path} lost {kind}"));
                assert!(
                    sites.is_subset(kept),
                    "{path} lost the source site of {kind}"
                );
            }
        }
    }
}
