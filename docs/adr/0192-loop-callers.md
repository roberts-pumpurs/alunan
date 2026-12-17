# 0192. Keep suspended callers in loop proofs

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Does a successful search prove that `noZero` can read its result
after control returns to the caller?

```sh
rg -n 'fn noZero|fn containsZero' tests/programs/obligations.alu
target/debug/alunan dump-lean --item noZero tests/programs/obligations.alu
target/debug/alunan prove-lean --item noZero tests/programs/obligations.alu
rg -n 'callers|returns|layout' src/adr_0110_verification/obligations/counted.rs
```

Find the negation after the call. Follow the return slot in the
continuation of the generated induction. Both the early match and
the exhausted search must resume the suspended frame there.

## Decision

Follow a chain of direct calls into a [counting loop](0184-counted-loops.md).
Each caller starts with one call on parameters. The rest of its block
returns without branching or calling again. Keep the exporter's
function, block and slot numbers for each definition.

Start the proof at the root. Execute the calls and loop setup. At each
loop header include the suspended frames, their next instruction and
the slot where each caller expects its answer. Check progress with
that stack intact. Run every return through the rest of the callers
before claiming a valid result. Lean checks the stack against the
program at entry and each back edge.

The explicit stack makes the generated goal longer. It also exposes
a wrong return slot or an uninitialized read after the call. There is
no assumed contract for the callee. Two calls to a looping helper in
the same block still need a separate argument about the intermediate
state.

## Check

Run `python3 -Bu tests/obligations.py`. Prove `countThroughHelper` and
the two callers in `twiceRemoved` at wasm32 width. Change the operand
of the negation in `noZero` to its own uninitialized destination.
Lean must reject both return paths. Require `twoCounts` to show the
remaining fuel goal and the source map.
