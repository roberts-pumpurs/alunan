# 0381. Replace one record in a sequence

## Can a failed insertion change the offset for key 4?

The [ordered index](../../tests/programs/ordered-slots.alu) holds keys
1, 2, 4 and 5. Inserting key 3 would move the last two records. What
happens if the allocator refuses a larger block?

```sh
rg -n 'fn put|appendGrowing|entries\[|3u32|ordered\(' tests/programs/ordered-slots.alu
```

Follow `put` past the search. For a missing key, it appends one record
before it shifts any entries. The `?` returns on allocation failure.
The caller checks all four keys and offsets, including offset 40 for
key 4. It then changes the offset for key 2 from 20 to 99. That path
returns before the append, even when the arena is full.

## Assign through the owner

Use `entries[i] = copy entry` on a mutable [sequence](0380-typed-sequences.md)
or an `&mut Sequence<Entry, A>` parameter. A record literal also works.
The value must have the sequence's exact `Copy` record type. Assignment
keeps the length, capacity and allocator identity. It needs no allocation
or release permission.

Prove `i < entries.len()` before the assignment. Spare capacity does
not count. The search uses the length of `prior` to prove the update
is in bounds. An append or a call with mutable access can change the
length. After the append, `put` checks the new length once before
the shift loop. Each assignment preserves that bound.

`items()` still lends a shared slice. Finish using that view before
the write. In the shift loop, each iteration copies the previous entry
out of a fresh view and writes it one slot to the right. Walking
backwards preserves the next source record. A mutable slice would
require rules for lending a range of records. A single assignment
reserves the owner while it evaluates the index and the value.

## Trace the write

```sh
rg -n 'Op::Store\(' src/adr_0036_compiler_architecture/{lower,interpret}.rs src/adr_0039_native_backend/mod.rs
rg -n 'sequence_owner|forget_length|Op::(BufferView|Store)\(' src/adr_0061_constraint_checking.rs src/adr_0060_loan_analysis.rs
```

The compiler reuses the indexed store for byte arrays. Searching for
`Sequence` alone misses the write. Follow the type of the stored value
to distinguish a record store. The interpreter replaces one initialized
slot. Native code copies the record with `memcpy` because an arena
can place a record at an odd byte offset.

## Checks

```sh
cargo test --locked --test sequence_check
cargo test --locked --bin alunan --test packages --test native_grep typed_sequence
```

The first byte holds a marker. Each entry has two 32-bit fields.
Blocks for one, two and four entries cost 8, 16 and 32 bytes. The
arena reclaims the blocks only on reset. At 57 bytes the fourth
entry fits and the fifth fails. At 56 bytes the third fails.
The interpreter test checks for live allocations at reset. On arm64
macOS, the native test runs the 57-byte case under AddressSanitizer
and UndefinedBehaviorSanitizer.
