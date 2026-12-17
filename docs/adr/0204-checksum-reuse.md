# 0204. Check a second checksum after the first loan ends

Accepted for the [reviewed checksum](0183-rust-checksum-proof.md) on arm64 macOS.

## Question

If Rust sees the old bytes after a swap, can the caller still return
true? Where would a pointer saved by the bridge appear?

```sh
rg -n 'swapSum|before|bytes\[' examples/rust-checksum/src/bin/reviewed.alu
rg -n 'slot|stale|theorem swap|assumed' verification/rust/Reuse.lean.in
rg -n 'global_decls|SAVED|WrongSwap' tests/rust-proof.py
(cd examples/rust-checksum && ../../target/debug/alunan dump-lean --locked \
    --bin reviewed --item swapSum --assume rust::checksums::digest)
```

Follow the two stores between the slices in the export. Both calls go
through `checksum` to the same assumed entry. Compare the argument of
each event with the bytes in the [loan](0187-checksum-loan.md). For
23 and 45, both orders give 68. The result alone misses the stale read.

## Decision

Give one storage slot a fresh logical identity for each loan. Only the
current identity maps to a block. Keep the token and length unchanged.
[Reuse.stale](../../verification/rust/Reuse.lean.in) proves that the
translated entry propagates an undefined read for every older grant
with nonzero length at most `isize::MAX`, for any replacement block.
An empty slice skips the read.

`Reuse.swap` checks both applications of the translated entry for every
pair of bytes. After the swap, the old grant fails and the fresh grant
supplies the reversed pair. The exported caller returns true and records
both byte lists in order. This proof uses one fixed answer per
symbol and shows why each result equals that answer. [Ordered calls](0211-checksum-answers.md)
cover different answers in the same execution.

Inspect the globals in Charon's extraction before Aeneas translates it.
Accept only named and anonymous constants. Skip declarations Charon
marks unused. This excludes even read-only statics, so the check needs
no rules about interior mutability. Keep the existing check for unknown
external functions.

## Trust and checks

The exported graph stores byte lists. Aeneas represents the raw pointer
with a byte token. The proof assigns the identities. The program reuses
a local array and never frees it. The model's `fail .undef` gives no
native use-after-free check.

Trust Alunan's loan checker to end the first borrow before the writes.
Assume the token for each call designates the current loan and that
`from_raw_parts` reads its initialized, contiguous bytes in one allocation,
stable until return. Byte alignment is one. Trust the generated C wrapper,
native ABI, compilers, Charon's coverage of reachable code, Aeneas
translation and library models.
The static check covers one way to retain a pointer. [ADR 0263](0263-checksum-pointer-uses.md)
also checks uses of the pointer and slice in three extracted bodies.
Neither check covers arbitrary callbacks, threads or allocators.

Run the [pinned check](../../examples/rust-checksum/README.md#check-the-proof).
Audit both theorems for dependencies outside `propext`, `Classical.choice`
and `Quot.sound`. Remove the swap and require the event proof to fail.
Use the first slice again after the writes and require Alunan to reject
the borrow. Save the input pointer in a mutable static in the generated
Rust entry and require Charon's global list to expose it. The native test
changes one byte and calls the same entry again at the same address.
