# 0200. Prove countdowns and reverse byte searches

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Why can a reverse search start at the slice length without reading
past the end? What stops it subtracting one on empty input?

```sh
rg -n 'reverseSearch|countBackAndForth' tests/programs/obligations.alu
target/debug/alunan prove-lean --item reverseSearch tests/programs/obligations.alu
rg -n 'reverse_input|descending|byteAt' src/adr_0110_verification
```

Find the bound on the counter at the header. Follow the true branch
through the subtraction and the read. The false branch returns without
either operation.

## Decision

Choose the induction from the operation that updates the counter.
For a [forward loop](0184-counted-loops.md) the distance to the word
limit decreases. For a countdown the counter itself decreases. Require
a positive counter before using the induction hypothesis at one less.
Lean checks the subtraction in the actual instruction sequence.

For a reverse search, carry the additional hypothesis that the counter
is at most the length of the input parameter. Establish it at entry.
Decrement before indexing, prove the new index strictly below the
length, then prove the early return or the back edge. The order of
instructions matters. A forward search checks the byte before the
increment and uses the loop guard to bound the read.

A loop with two possible directions uses a different measure.
See [distance to a target](0201-distance-to-target.md) for `seek`.

## Check

Run `python3 -Bu tests/obligations.py`. Check the reverse search and
a wasm32 countdown followed by an ascending loop on the same variable.
Replace the decrement with zero, allow the loop to run at zero and
read the previous index before the decrement, one change at a time.
Lean must reject each proof.
