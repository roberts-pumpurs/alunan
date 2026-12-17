# 0201. Prove progress by distance to a target

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Why can `seek` move in either direction without running forever
or overflowing a word?

```sh
rg -n 'fn seek|fn reducePair' tests/programs/obligations.alu
rg -n 'Measure::Distance|approaching|cases direction' src/adr_0110_verification
target/debug/alunan prove-lean --target wasm32-wasip2 --item seek tests/programs/obligations.alu
```

Compare the proof with `dump-lean` for the same item and target.
Follow the two branches through their shared jump to the loop header.
The graph uses slot numbers, so use the instruction map to find each
update in the source.

## Decision

When the header tests `i != target` and both arms rejoin before the
back edge, try induction on the distance to the target parameter.
Compute `(i - target) + (target - i)` in Lean's natural numbers.
The smaller operand minus the larger gives zero. The program itself
never computes this measure.

Equality takes the exit immediately. Otherwise the direction test
gives either `i < target` or, together with the header test,
`i > target`. The first allows an increment even when the target is
the largest word. The second allows a decrement even when the target
is zero. Lean executes each arm and the shared jump. To reuse the
induction hypothesis, the new counter must fit the target width and
its distance must be strictly smaller.

The [generated theorem](../../src/adr_0110_verification/obligations.rs)
guarantees termination with a valid result. It does not specify the
returned value. In `reducePair`, either counter can increase while
their sum decreases. The generator leaves the fuel goal and both
input bounds visible to the author.

## Check

Run `python3 -Bu tests/obligations.py`. Prove `seek` for arbitrary
inputs at host and wasm32 widths. In each arm separately, change the
step to zero and then reverse its direction. Each graph must still
type check and the original proof must fail.
