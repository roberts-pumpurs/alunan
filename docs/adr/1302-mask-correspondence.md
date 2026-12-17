# 1302. Check the four-byte mask against bytewise XOR

## Which key byte masks byte 16 of a 17-byte payload?

```sh
rg -n 'xorCycle|Hello' tests/library/codecs.alu
rg -n 'fn xorCycle|offset|bitXor' src/library/bytes.alu
rg -n 'v5:|v9 ==|%end =|vector.shuffle|%offset =' scripts/mlir/lower.py
```

The [codec](../../tests/library/codecs.alu) passes a four-byte key.
Its five-byte example never takes the vector path. Follow the offset in
[xorCycle](../../src/library/bytes.alu) for a longer input. After 16
stores the checked loop holds four in `v5`. It resets that value to
zero before reading the next key byte. The [MLIR loop](../../scripts/mlir/lower.py)
finishes one vector at `%end = 16`. Its first scalar store uses
`%j = 0` at destination index 16. Both read key byte zero.

## Decision

Check the [ADR 0900](0900-checked-mask-mlir.md) specialization on
arm64 macOS. For one call starting at phase zero, byte `i` must equal
the original byte XOR `key[i % 4]`. Each call starts over, even if a
previous call stopped partway through the key.

The [runner](../../tests/mlir-mask/check.py) gets a fresh checked dump
of the codec and pipes it through the real lowerer. It checks the
[version and target](1300-checked-scalar-mlir.md) before accepting the
helper. The [reader](../../tests/mlir-mask/graphs.py) checks the call,
the six blocks of the helper and the emitted module. It rejects changes
to the reset, the scalar bound or the store. A search of the source
cannot establish which instructions the compiler actually emitted.

The reader checks a single instruction sequence. It checks source
paths and accepts changes to line and column numbers. An extra effect
in the helper fails the check. Even a harmless local renumbering can
require a new review. When the loop changes, compare its operands
and branches with the equations in [Mask.lean](../../tests/mlir-mask/Mask.lean)
before updating the reader.

## What Lean proves

The runner copies the 16 indices from `vector.shuffle` into `Mask.shuffle`
on every run. Both inputs to that instruction are the same four-byte
key. Index 4 therefore selects the same byte as index 0. The theorem
`shuffle_phase` checks the selected key byte modulo four in every lane.

The model records each store as an index and an eight-bit value. It
lists vector lanes in increasing order. For any natural length, input
bytes and four-byte key, `correspondence` proves that both store lists
equal `bytewise`. The theorem `coverage` gives the exact index list
from zero up to the length, excluding the length. No index repeats.

The checked offset can reach four, but `checked_phase` proves its
value after reset is always `i % 4`. The vector prefix ends at
`length - length % 16`. Each aligned step fits in the prefix.
The remaining zero to 15 bytes use `j % 4` because the prefix contains
whole key cycles. For two calls, `split_call` proves agreement with
one uninterrupted call when the caller rotates the second key by the
number of bytes consumed.

## Reproduce the check

Run at the repository root with the compiler for this checkout, Xcode,
Python 3.9 or later and the [MLIR 21.1.8 tools](0900-checked-mask-mlir.md#how-to-check-the-translation).
Select Lean directly to keep Xcode's Clang on the search path.

```sh
export ALUNAN="$PWD/target/debug/alunan"
export LEAN="$HOME/.elan/toolchains/leanprover--lean4---v4.36.0/bin/lean"
export PATH="$PWD/target/mlir-21.1.8/bin:$PATH"
python3 -Bu tests/mlir-mask/check.py
```

The runner keeps the dump in memory and writes generated code and
caches to a private temporary directory. It treats Lean warnings as
errors and imports the proof in a fresh process. The [audit](../../verification/Audit.lean)
checks each named theorem and its transitive axiom dependencies.
It allows only `propext`, `Classical.choice` and `Quot.sound`.

Against the compiler and lowerer at `18b0b160`, the reader rejected
18 graph mutations and 14 MLIR mutations. The
[existing driver](../../scripts/mlir/check.py) compared 74 frames and
67,798 bytes with the interpreter and optimized C.
Its [C loop](../../scripts/mlir/check.c) also checks the key and both
margins in three layouts.

The [probe](../../tests/mlir-mask/probe.c) masks 17 zero bytes with
`37 fa 21 3d`. The runner changes the first shuffle index from 0 to 1.
Both objects build and both probes exit 0. Only byte zero changes,
from `37` to `fa`.
Lean finds `shuffle_phase` false for the extracted mutant lanes.
The [reference](../../scripts/mlir/check.alu) compiled through C returns
0 for the original bytes and 7 for the mutation.

## Scope

Trust the compiler to report its checked graph and the reader to map
these instructions to the Lean model. The proof assumes a fixed four-byte
key and independent destination bytes. The native tests rely on the
[caller's obligations](0900-checked-mask-mlir.md#decision), including
live disjoint ranges and `length <= PTRDIFF_MAX`. The proof covers
neither source elaboration nor the rest of the caller. It leaves machine
arithmetic, memory safety, the ABI, LLVM and other targets open.
