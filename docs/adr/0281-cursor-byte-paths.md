# 0281. Check both byte returns during cursor induction

Accepted for [automatic totality](0100_formal_verification/0103-obligations.md).
This extends [guarded cursor induction](0278-guarded-cursor-induction.md).

## Question

Does `scan` still finish if `next` returns 255 whenever the updated
count differs from three? At four, the first pull returns zero and
the caller exits. At five, the first pull returns 255 and the caller
enters the loop with four bytes left.

```sh
file=tests/programs/fallible-finite-cursor.alu
dir=$(mktemp -d)
sed 's/left > 2/left > 1000000000/;s/left == 1/left != 3/' "$file" > "$dir/Scan.alu"
rg -n 'self.left|src.next|first ==' "$dir/Scan.alu"
rg -n 'upper_guard|success|extra' src/adr_0110_verification/obligations/cursor.rs
target/debug/alunan dump-lean --item scan "$dir/Scan.alu"
target/debug/alunan prove-lean --item scan "$dir/Scan.alu"
target/debug/alunan prove-lean --item scan --target wasm32-wasip2 "$dir/Scan.alu"
```

Use the instruction spans to match the two calls to `src.next()`.
Follow the false edges of the zero test and upper guard to
`.storeField`. The branch after that write selects the byte. Follow
both returns through the caller's `.propagate` to see which paths
reach the loop header.

## Decision

The [generator](../../src/adr_0110_verification/obligations/cursor.rs)
distinguishes a guard before the write from a byte test after it.
For example, `left > 3` after the write puts no upper bound on the
number of pulls. The generator follows the two edges to return blocks
and counts their instructions and exits. It leaves the comparison and
operand order to the [pull proof](../../src/adr_0110_verification/obligations/cursor_pull.lean).
Lean splits on the Boolean result of equality or ordering in the
exported graph at each call site. The double negation rewrite in the
proof checks that the goal contains `Nat.beq`. Without it, Lean can
split on an unrelated equality and leave the actual branch unresolved.

The [asymmetric example](../../tests/cursor-obligations.py) uses
`3 <= self.left` and copies 255 through a local variable. The two
returns take five and four steps. The [induction](../../src/adr_0110_verification/obligations/cursor_induction.lean)
uses the shorter return to count 40 steps from entry or 33 from the
loop header. After those steps, the caller that received zero has
exited or reached the header. The caller that received 255 needs one
more step to reach the header. `Scan.resume` checks that step only on
the longer path. A segment must end with no outstanding loan, so a
large difference between the return lengths can still leave a goal open.

For every byte, [advances](../../src/adr_0110_verification/obligations/cursor.lean)
checks that the suspended owner slot is empty and the caller gets
the callee's final count. That count must decrease. The loop proof
requires the predecessor count and a valid Boolean at the header.
The theorem covers every input that fits the target word and leaves
the Boolean answer unspecified.

## Limits and checks

A third byte path requires another split. With a limit of two, the
[finite proof](0271-finite-cursor-scan.md) still fits the 4,096-step
budget. Without a guard or with a limit of one billion, the generator
leaves the fuel goal open and reports both call spans.

Run `cargo build --locked` and `python3 -Bu tests/cursor-obligations.py`.
At 32 and 64 bits, the test makes each return read a slot that only
the other path initializes. Lean rejects each change separately.
It also rejects storing the old count or resetting the count to one.
