# 1102. Separate ordered byte ranges from store replay

## What survives when the fifth insert runs out of memory?

```sh
rg -n 'Arena.fixed|exercise|rebuild' examples/store-index/tests/growth/src/main.alu
rg -n 'ordered_bytes|nextOperation|put\(|Sequence.free' examples/store-index/src/lib.alu
rg -n 'fn (put|search|delete)|appendGrowing|entries\[' examples/ordered-bytes/src/lib.alu
```

The [store caller](../../examples/store-index/tests/growth/src/main.alu)
inserts `e`, `d`, `b`, `a` and then `c`. On a 64-bit target the first
three allocations use all 224 bytes of the fixed arena. Inserting `c`
would move `d` and `e` to the right. Follow
[`put`](../../examples/ordered-bytes/src/lib.alu) to `appendGrowing`.
It requests space before either move. The refusal leaves `a`, `b`, `d`
and `e` readable in that order.

The [store](../../examples/store-index/src/lib.alu) discards all four.
The second transaction contains the failed put. Returning the first
four keys would expose part of that transaction. On `OutOfMemory`,
`rebuild` frees the sequence and leaves the index empty. The caller
can retry with the same log.

## Decision

Keep transaction validation, the accepted byte count and the stop
reason in [store replay](0630-store-index.md). Translate each decoded
operation into a call to `put` or `delete`. The
[ordered_bytes package](../../examples/ordered-bytes/README.md)
compares keys in unsigned byte order. It replaces both ranges on a hit.
Deletion shifts later entries left. The next insert can reuse the last
slot without growing the sequence.

Keep [typed sequence operations](0380-typed-sequences.md) intrinsic.
The [checker](../../src/adr_0036_compiler_architecture/lower/buffers.rs)
matches the allocator identity in `Sequence<Entry, A>` with the handle
that grows or frees it. A call to `put` requires `Alloc<A>` and
`Free<A>` even when the key already exists. Reads and deletion need
neither effect.

## Consequences

```sh
rg -n 'entryAt|ordered_bytes|live' examples/store-index/{alunan.lock,src/lib.alu}
rg -n 'entryAt|items\(' examples/store-compact/src/lib.alu
```

The compactor still imports `entryAt` from `store_index`. A search there
now stops at `orderedEntryAt`. Follow the import alias and the
[lock](../../examples/store-index/alunan.lock) to find the bounds check.
The sequence length includes retired slots. The store keeps the live
count private. Other callers must keep the count returned by each edit
with the same sequence and unchanged bytes. The four offsets in an
`Entry` cannot identify the source buffer.

The [inventory](../../scripts/library-inventory/alunan.py) counts 249
public declaration paths and 59 bare names before and after the move.
The collection already lived in application code. Refresh the locks
for `store_query`, `store_compact` and its test caller with `alunan check`
in each directory.

The [package verifier](../../examples/ordered-bytes/verify.py) exercises
the collection without a log decoder. The
[replay comparison](../../examples/store-index/verify.py) checks the
store against a Python dictionary in both engines.
