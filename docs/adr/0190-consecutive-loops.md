# 0190. Prove consecutive loops from the state at each exit

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

If two loops increment the same counter, what starts the second
induction when the first loop runs zero times?

```sh
rg -n 'fn consecutive|fn passes' tests/programs/obligations.alu
rg -n 'parent|group|on_exit' src/adr_0110_verification/obligations/counted.rs
target/debug/alunan prove-lean --item consecutive tests/programs/obligations.alu
```

Find the first false guard in the generated proof. Follow the jump in
the exported graph to the next header. The call to `loop1` uses the
counter in that frame. No reset occurs between the loops.

## Decision

Follow each outer exit until it returns or starts the next counting
loop. Reject a repeated header during recognition. Require distinct
counters only within a [nest](0188-nested-induction.md). A completed
loop can lend its counter to a later loop.

Build the proof backwards from the return. Each outer induction must
establish the next induction on its false branch. A nested induction
still resumes its parent's increment. Preserve the bounds of initialized
scalars that any loop changes, including values first changed in a later
pass. Leave temporary slots unconstrained.

This repeats the frame at each header. Lean checks the actual slot
values at each transition. The theorem covers termination and a valid
return value. It does not specify which value the final counter holds.

## Check

Run `python3 -Bu tests/obligations.py`. Replace each increment in
`consecutive` with zero separately. Lean must reject the corresponding
step. Prove `passes` for wasm32, where the second pass uses the first
pass's counter as its limit. See [0192](0192-loop-callers.md) for
loops inside a called helper.
