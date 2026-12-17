# 0210. Prove progress when a counter resets

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Why does `resetPair(1, 3)` terminate when the step from `(1, 0)` to
`(0, 3)` increases the [sum of the counters](0208-counter-sums.md)?

```sh
rg -n 'fn resetPair|row -=|column =' tests/programs/obligations.alu
rg -n 'sum_induction|resets|strongRecOn|apply ih' src/adr_0110_verification/obligations
target/debug/alunan prove-lean --target wasm32-wasip2 --item resetPair tests/programs/obligations.alu
```

Run `dump-lean` with the same arguments. Follow the branch on the
column through both arms and the jump back to the header. The proof
uses slot numbers. Match them to the copies in the entry block and
use the instruction map to find the assignments in the source.

## Decision

Keep the sum for counters that only change by in-place addition or
subtraction. If the loop assigns a copy or constant to a counter, try
lexicographic order. Put those counters last and keep slot order within
each group. The generator tries one order. A copy through a temporary
can look like a reset, so a valid loop may still leave an open goal.

The [induction proof](../../src/adr_0110_verification/obligations/sum.lean)
uses a natural number with one digit per counter in base `2^bits`.
For `resetPair` the rank is `row * 2^bits + column`. A column decrement
lowers the rank by one. A row decrement lowers it by `2^bits` before
the reset adds back at most `2^bits - 1`. The program never computes
this rank.

Lean checks the arithmetic, each word bound and strict descent on
every path back to the header. The theorem covers every valid pair
of inputs and guarantees a valid return value. It leaves the value
unspecified.

## Check

Run `python3 -Bu tests/obligations.py`. Prove `resetPair` at native and
wasm32 widths. In `tick`, the seconds counter comes first in the source
but last in the rank. It resets to 59 when the minutes decrease.

In `resetPair`, stall the column, subtract two from a row of one, reset
both counters, or redirect the shared jump to itself. Each graph must
type check and fail the proof. For the nested byte search in
[`matches`](../../tests/programs/comptime.alu), check that Lean still
shows the fuel goal, both length bounds and both byte bounds.
