# 0184. Generate induction proofs for counting loops

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Can `reach` wrap its counter, or run forever when the starting value
already exceeds the limit?

```sh
rg -n 'fn reach|while i|containsZero|odd' tests/programs/obligations.alu
rg -n 'fn levels|back edge' src/adr_0110_verification/obligations/counted.rs
rg -n 'increasing|resume|apply ih' src/adr_0110_verification
target/debug/alunan prove-lean --target wasm32-wasip2 --item reach tests/programs/obligations.alu
```

Compare the generated proof with the graph from `dump-lean` for the
same item and target. Follow `step`, `explore` and `Steps.finite` in
[Alunan.lean](../../verification/Alunan.lean) for the return witness.

## Decision

Try induction when entry jumps to a test, one arm increments a word
and jumps back, and the other returns. Use the exporter's slot numbers.
At the header keep unchanged inputs and a representable counter.
For a scalar initialized before the loop and assigned inside it,
quantify over all values in range. Prove the bound at entry and
again after each iteration. For example, the Boolean in `parity`
must stay below two. Allow any contents in temporary slots,
including no value. Each iteration must initialize the temporaries it reads.

[Execute each block](../../src/adr_0110_verification/obligations/level.lean)
in Lean, including its exit. On the true branch prove that adding one
fits the target word and restores the header state. The remaining
distance to the word limit decreases. On the false branch prove the
return value valid. This covers an immediate exit too. Compose the
finite paths to get a fuel witness for each input.

A [byte search](../../src/adr_0110_verification/search.lean) adds a
test before the increment. Prove the index is in range using the
header condition. Split on equality, check the early return and use
induction on the remaining branch.

The compiler guesses the invariant. Lean checks the entire execution
against the exported graph. Range facts can be too weak for related
values. [Nested loops](0188-nested-induction.md) use a separate
induction at each header. The proof establishes
termination and a valid result. A claim about the exact final value
needs a specification.

## Check

Run `python3 -Bu tests/obligations.py`. Prove `count` for arbitrary byte
slices and `reach` for arbitrary wasm32 words. Change the exported
increment to zero. The graph still type checks but the induction step
must fail. Prove `parity` and `containsZero`. Substitute the length for
the index and require the byte read proof to fail. See [0190](0190-consecutive-loops.md)
for consecutive loops and the remaining fuel goal.
