# 0215. Prove totality for nested byte searches

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Can `matches` read past either slice? If the line has the largest
representable length and the pattern is empty, can `start += 1` overflow?

```sh
rg -n 'fn matches|start|pattern' tests/programs/comptime.alu
rg -n 'window_induction|reverse\(op\)|fits|inside|complete|byteAt\?' src/adr_0110_verification/obligations
target/debug/alunan prove-lean --item matches tests/programs/comptime.alu
```

Run `dump-lean` with the same arguments. Follow both false branches
of `&&` to the test for a full match. The proof names the counters
`i0` and `i1` by loop depth. To identify their slots, follow the two
additions on the jumps back to the headers. Use the instruction map
to locate each read in the source.

## Decision

Use [nested induction](0188-nested-induction.md) when a length check
precedes the outer loop and the inner loop compares two bytes before
it advances. The [generator](../../src/adr_0110_verification/obligations/counted.rs)
takes the headers, counters, length operand and step counts from the
checked graph. Lean executes the exported blocks, including all three
returns. Equivalent searches with different control flow can leave an
open goal.

Either operand can come first in each comparison. For `i < pattern.len()`,
the generator takes the length from the right. For `pattern.len() > i`,
it takes the length from the left. The same rule pairs `<=` with `>=`
at the outer header. The exported instructions and their source spans
stay in source order. If the pattern byte comes first in the equality,
Lean checks its index before it checks the addition for the line byte.

The first branch returns if the pattern is longer than the line.
On the other branch, subtraction is safe. The outer guard then gives
`start + pattern.len() ≤ line.len()`. The
[inner guard](../../src/adr_0110_verification/obligations/window_bytes.lean)
requires `i < pattern.len()` before either read. Together these bounds
put `start + i` inside the line and `i` inside the pattern.

Keep `i ≤ pattern.len()` at the inner header. The reset establishes
this bound and each successful comparison preserves it. If the full
match test fails, `i` must be smaller than the pattern length. The
pattern therefore has at least one byte, so `start < line.len()`.
An empty pattern returns before the increment.

Each increment reduces the distance to the target word limit at
its own header. Lean proves a finite execution with a valid Boolean
for every pair of valid byte slices. The separate
[matcher proof](../../verification/Matcher.lean) specifies which Boolean
to return.

## Check

Run `python3 -Bu tests/obligations.py`. Prove the original search at
native and wasm32 widths. The wasm32 launcher rejects the fixture's
`main(argv)`, so the test copies `matches` verbatim into a temporary
module. In a renamed search with the parameters reversed, prove
`pattern.len() > i` at both widths. Then swap the operands of the other
four comparisons and prove the search again at both widths.

Break the length checks, each read, each increment and the full match
test. Each changed graph must type check and fail the proof. In
particular, `pattern.len() >= i` admits a read at the end of the pattern.

[Entry guards](0233-entry-guards.md) now cover an early return for
an empty pattern. Add a branch inside the inner update instead.
Check that the author sees
the inner guard's source span, the fuel goal and both inputs' length
and byte bounds.
