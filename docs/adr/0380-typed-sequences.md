# 0380. Grow a sequence of record values

## Which matches survive a failed append?

The [caller](../../tests/programs/typed-sequence.alu) records two matches
on line 7. The third append needs room for a match on line 9. If the
allocator refuses that request, can the caller still read both matches
on line 7?

```sh
rg -n 'Sequence<|appendGrowing|items\(|found\(|Sequence.free' tests/programs/typed-sequence.alu
```

Follow `third` to the error arm. Before it returns the error, `collect`
takes a fresh view and checks the line and byte range of both earlier
matches. The error arm also checks that the view still has two elements.
The deferred call frees the block that holds them.

## Separate the element type and the allocator

Import `Sequence` and `appendGrowing` from `alloc`. In
`Sequence<Match, A>`, `Match` determines the record layout. The allocator
identity `A` determines which handle can grow and free the sequence.
The same handle can serve another layout. The caller also builds a
`Sequence<Mark<u32>, A>` with a byte tag and a 32-bit value.
[Record specialization](0300-ordinary-type-parameters.md) determines the
type of the value field before the compiler checks the append.

`Sequence.empty()` needs a declared type and requests no storage.
`appendGrowing` takes one record and requires both `Alloc<A>` and
`Free<A>`. Capacity starts at one element on the first append and
doubles when full. Growth must succeed before the sequence releases
its previous block. An append within capacity makes no allocator call.

`items()` borrows the initialized elements as a record slice. The
caller proves each index is in range, as `found` does with `at` and
`items.len()`. A later append needs exclusive access even when the
sequence has spare capacity. Finish using the view first. An indexed
read copies a record, so the caller can keep that value across growth.

Elements must implement `Copy` and contain no borrowed views or
resource owners. Copying an element out of a live sequence would
otherwise need rules for its loans or for transferring its resources.
Cleanup releases the allocation once, including on an early return
through `?`. It never runs per-element cleanup.

## Trace the storage

```sh
rg -n 'View::Records|Self::Records|struct Storage' src
rg -n 'Op::(Append|BufferView|Index|Free)' src/adr_0036_compiler_architecture/interpret.rs src/adr_0039_native_backend/mod.rs
```

Searching for `Sequence` alone misses the runtime operations. The
compiler reuses the ownership and loan checks for allocated storage.
Follow the destination type of `BufferView` to the record slice and
the input type of `Append` to the concrete record. A separate set of
sequence operations would make this search shorter but would duplicate
the rules for invalidating views and releasing a moved owner.

```sh
rg -n 'allocate_records|free_records|fn record_layout|append_record' src
```

The interpreter asks the allocator for typed slots. A fixed arena
charges the size of the target record, including padding. For example,
on a 64-bit target each match costs 24 bytes and each mark costs 8.
The [native append](../../src/adr_0039_native_backend/sequence.c)
uses the size of the generated C record. Both engines check the new
capacity and byte count before requesting a replacement.

An arena can place a record immediately after a one-byte buffer.
Native indexing copies the record into an aligned local with
`memcpy`. This also applies to record slice literals. The C slice
uses a `const void *`, so follow its generated `Parts` type and the
destination of the copy to find the element layout. The compiler
checks that layout before it emits C.

## Checks

```sh
cargo test --locked --test sequence_check
cargo test --locked --bin alunan --test native_grep --test packages typed_sequence
```

The interpreter and the sanitized native test each refuse one allocation
at a time. The fourth match fits in the third block. The two marks
need two more requests. On success the allocator receives five releases.
On failure it receives one for each successful request. The package
test imports a generic record under a different name and stores it in
a fixed arena after a one-byte buffer.
