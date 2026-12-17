# 0184. Generate induction proofs for counting loops

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Can `reach` wrap its counter, or run forever when the starting value
already exceeds the limit?

```sh
rg -n 'fn reach|while i' tests/programs/obligations.alu
rg -n 'fn counted|back edge' src/adr_0110_verification/obligations.rs
rg -n 'increasing|resume|apply ih' src/adr_0110_verification/*.lean
target/debug/alunan prove-lean --target wasm32-wasip2 --item reach tests/programs/obligations.alu
```

Compare the generated proof with the graph from `dump-lean` for the
same item and target. Follow `step`, `explore` and `Steps.finite` in
[Alunan.lean](../../verification/Alunan.lean) for the return witness.

## Decision

Try induction when entry jumps to a test, one arm increments a word
and jumps back, and the other returns. Use the exporter's slot numbers.
At the header keep the input values and a representable counter. Allow
any contents in temporary slots, including no value. This forces the
proof to check that each iteration initializes the temporaries it reads.

[Execute each block](../../src/adr_0110_verification/counted.lean)
in Lean, including its exit. On the true branch prove that adding one
fits the target word and restores the header state. The remaining
distance to the word limit decreases. On the false branch prove the
return value valid. This covers an immediate exit too. Compose the
finite paths to get a fuel witness for each input.

The compiler guesses the invariant. Lean checks the entire execution
against the exported graph. Another value updated across the back edge
needs a stronger invariant. Leave that witness open instead of reducing
the body with unknown state. The proof establishes termination and a
valid result. A claim about the exact final value needs a specification.

## Check

Run `python3 -Bu tests/obligations.py`. Prove `count` for arbitrary byte
slices and `reach` for arbitrary wasm32 words. Change the exported
increment to zero. The graph still type checks but the induction step
must fail. The extra Boolean in `parity` leaves the fuel goal visible.
