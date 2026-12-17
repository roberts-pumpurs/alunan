# 0188. Compose proofs for nested counting loops

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

If the column counter stops advancing, can the row counter still
prove that `nested` terminates?

```sh
rg -n 'fn nested|fn triangular|while ' tests/programs/obligations.alu
rg -n 'levels|counter|on_exit' src/adr_0110_verification/obligations/counted.rs
rg -n 'increasing|apply ih' src/adr_0110_verification
target/debug/alunan prove-lean --item nested tests/programs/obligations.alu
```

Look up each loop header in `dump-lean` for the same item. The header
number comes from the exporter. Follow the false branch of the column
test to the row increment. Only that branch can use the row induction
hypothesis.

## Decision

Recognize nested [counting loops](0184-counted-loops.md) with a
distinct word counter at each level. Require the inner exit to jump
back to the enclosing test after the outer increment. Emit an
[induction](../../src/adr_0110_verification/obligations/level.lean)
for each level using its actual block number and instruction counts.

The outer counters keep their values and guard facts during the inner
proof. A loop can use the current outer index as its limit. Check entry
even for zero iterations. Require the innermost step to establish its
own progress. When that loop exits, prove the enclosing step and restore
its invariant. The outermost exit must return a valid result.

The generated proof repeats the machine slots at every header. This
makes the proof longer, but a failed induction shows both the expected
and observed slot values. The proof covers termination and result
bounds. A claim about the final parity needs a separate specification.

## Check

Run `python3 -Bu tests/obligations.py`. Change each increment of
`nested` to zero in turn. Both graphs still type check. Lean must reject
the corresponding induction step. Prove `triangular` at wasm32 width
with three counters and one changing Boolean. See [0190](0190-consecutive-loops.md)
for two consecutive loops that share a counter.
