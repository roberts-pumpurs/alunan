# 0269. Prove totality for a mutable word receiver

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Can `Counter.next` subtract one at zero? Does proving that each call
returns also prove that `scan` finishes?

```sh
file=tests/programs/fallible-finite-cursor.alu
rg -n 'fn next|self.left|src.next' "$file"
target/debug/alunan dump-lean --item Counter.next "$file"
target/debug/alunan prove-lean --item Counter.next "$file"
target/debug/alunan prove-lean --item scan "$file"
```

Follow the first `.loadField` through the equality test and branch.
Zero returns `Ok(None)`. Counts above two return `Err(Fault.Broken)`.
Only one and two reach the subtraction. The [exported cell](0260-fallible-cursor-machine.md)
omits the field name. Use the instruction spans to find `self.left`
in the [source](../../tests/programs/fallible-finite-cursor.alu).

## Decision

The [generator](../../src/adr_0110_verification/obligations.rs) reads the
signature of the exported root. For a mutable record with one unrefined
`usize` field, it supplies `.cell x` for every natural number `x < 2^p.bits`.
Lean checks entry against the graph's parameter types and checks the
target width. The theorem requires a finite run with no events and a
valid value of the declared result type.

The [reader](0265-reader-eof.md) stores a Boolean in the same kind
of cell. Lean simplifies `Ty.cellField` at entry to recover the field
type from the graph. The count must fit a target word. The EOF flag
must fit a Boolean.

The [machine](../../verification/Alunan.lean) encodes a comparison as
one or zero. A branch tests that number against one. For acyclic proofs,
[branchBool](../../src/adr_0110_verification/obligations/branch_bool.lean)
reduces the test to the comparison. Lean can then use the failed zero
test to rule out underflow.

The theorem allows either result variant. It says nothing about the
final count because `Program.run` discards the root frame. The last command uses
[a separate proof](0271-finite-cursor-scan.md) that each pull returning
`Some` restores a smaller count. [ADR 0273](0273-cursor-induction.md)
proves progress without the upper guard when the second comparison
tests for a nonzero count.

## Check

Run `cargo build --locked` and `python3 -Bu tests/cursor-obligations.py`.
At 64 and 32 bits the [test](../../tests/cursor-obligations.py) checks
the full input range and separately checks `Ok(Some(255))` at two,
`Err(Fault.Broken)` at the largest word and rejection of the next integer.
Reversing the zero branch leaves a goal at zero. Replaying a proof
against the other target fails the width check.
