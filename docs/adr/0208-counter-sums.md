# 0208. Prove progress with a sum of counters

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Why does `reducePair` terminate when either counter can increase?
Can either arm increment the largest word?

```sh
rg -n 'fn reducePair|fn mergePairs|fn resetPair' tests/programs/obligations.alu
rg -n 'sum_induction|strongRecOn|apply ih' src/adr_0110_verification/obligations
target/debug/alunan prove-lean --target wasm32-wasip2 --item reducePair tests/programs/obligations.alu
```

Compare the proof with `dump-lean` for the same item and target.
Follow the two tests for `||` and the jump from `break` to the return.
The [proof template](../../src/adr_0110_verification/obligations/sum.lean)
executes each instruction with the same tactics. To find the source
of a failed bound, match the slot numbers to the exported graph and
follow the instruction map.

## Decision

If the [counting proofs](0184-counted-loops.md) do not recognize
a loop, try the sum of two or more `usize` counters. Look for locals
initialized in the entry block and updated in place by addition or
subtraction in the loop. Lean computes the sum in natural numbers
so it can exceed the largest word.

At the header, assume each counter fits the target width. Split on
the comparisons in the exported program. In `reducePair`, each path
back to the header subtracts two from a counter of at least two and
adds one to a counter of at most one. If both counters are at least
two, the loop exits before either update.

Lean checks each operation, both new word bounds and the strict
decrease before reusing the induction hypothesis. For a single loop,
each instruction and block exit runs at most once between visits to
the header. Their count bounds the steps the tactic tries for one
iteration. Lean still needs a proof for every path. The theorem
guarantees termination with a valid result. It leaves the Boolean
answer unspecified.

In `resetPair`, resetting the column can increase the sum. The author
gets the fuel goal and both input bounds. A lexicographic measure on
the row and column would decrease even on the reset.

## Check

Run `python3 -Bu tests/obligations.py`. Check `reducePair` at native
and wasm32 widths and a call to the three-counter loop in `mergePairs`.
In each arm, subtracting one leaves the sum unchanged and subtracting
three can underflow. Reverse the break test to allow an increment at
the largest word. All five graphs must type check and fail the proof.
