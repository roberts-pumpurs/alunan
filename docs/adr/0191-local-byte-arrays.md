# 0191. Record writes to fixed byte arrays in the executing frame

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

When a function copies a buffer, then overwrites the original, which
bytes does a helper see through a slice of the copy?

```sh
rg -n 'savedByte|saved|buffer' verification/array.alu
target/debug/alunan dump-lean --machine --item savedByte verification/array.alu
rg -n 'copyArray|storeByte|slice|passable' verification/Alunan.lean
rg -n 'changes|independent' verification/ArrayChecks.lean
```

Look up the two store instructions in the source map. Follow the
destination slot before and after each step. The helper receives a
slice of the slot written by `copyArray`.

## Decision

Add fixed local arrays and immutable byte slices to the [V3
graph](0135-checked-lean-export.md). The new instructions preserve the
meaning of existing graphs. The verification lock covers the full
semantics source.

Give a mutable array its own local type. Check the fill byte and length
against the target limits. A copy requires the source length to match.
A store replaces one byte in the selected slot and returns Unit in the
instruction's result slot. Read all operands from the starting frame.
Check the index before updating. Check both endpoints of a half-open
slice before extracting the bytes. Invalid dynamic accesses get stuck.

A list value records contents. It carries no address. A copy can share
an immutable list internally because later stores replace only the
selected slot. A slice records the bytes observed at creation. This
relies on the compiler's [loan check](0060-loan-analysis.md) preventing
conflicting writes while that view is live. [Mutable slices](0197-mutable-ranges.md)
retain their base and offsets.
[Whole-array loans](0196-mutable-call-loans.md) can cross an internal
call. Heap allocation and release still need a lifetime model.

## Check

Run `cargo test --locked --test lean` and `python3 -Bu tests/lean.py`.
Compare the interpreter, native executable and Lean for a store at each
of three positions and a skipped write at the length. Check the two
[changes](../../verification/ArrayChecks.lean) and the returned byte.
Change the destination to a read-only slot. Lean must reject the graph.
Run a store at the length, a reversed range and an oversized end. Each
must get stuck. Compare the WebSocket server's `trim` graph with the
isolated driver on empty input, spaces, tabs and an internal space.
