# 0264. Prove a shared decision once in a byte search

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

In `scan`, why is it safe to increment `i` after the break test when
one branch has already incremented it?

```sh
rg -n 'joined =|stop =|chain =|unsupported =' tests/obligations.py
rg -n 'window_joins|window_update|join\{block\}|apply ih' src/adr_0110_verification/obligations
```

Follow the replacements in [the test](../../tests/obligations.py)
back to `matches` in [comptime.alu](../../tests/programs/comptime.alu).
The first decision increments `i` only when the pattern has one byte.
Both paths reach `if i == pattern.len() { break; }` in block 15.
At each `apply join15` in the proof, follow the preceding `resume`
steps in the graph. Lean infers the index from the resulting frame.

## Decision

[The generator](../../src/adr_0110_verification/obligations/counted.rs)
follows jumps from the byte comparison to the inner header or the
[full-match test](0252-nested-search-break.md). It records a dependency
on the next decision in each arm. When two arms reach the same
decision, the generator emits one [local lemma](../../src/adr_0110_verification/obligations/window_join.lean)
before the proofs that use it. Guard failures and breaks share the
lemma for the full-match test.

Each incoming path must keep the inputs and outer offset and prove
`i1 ≤ j ≤ pattern.len()`. Here `i1` is the index at the inner header
and `j` is the index at the join. If the break test fails, the upper
bound becomes strict. Adding one stays within the pattern length and
gives `i1 + 1 ≤ j + 1` for the back edge. Lean checks the actual
instructions on each arm. The theorem proves termination and a valid
Boolean. It says nothing about which inputs match.

The generator emits one proof per shared decision and one application
per incoming arm. Each lemma lists the frame slots, so its size also
depends on the number of locals. The lemma forgets temporary values
and facts specific to one arm. A proof that needs those facts can
remain open. A cycle inside the update needs another induction.

## Check

Run `cargo build --locked` and `python3 -Bu tests/obligations.py`.
At native and wasm32 widths, the test checks three consecutive joins.
Changing the first step to two exceeds the join bound for a one-byte
pattern. This explains why the proof fails even when the addition fits
in a word. Lean must also reject a read at the pattern length and a
stalled inner or outer counter. Adding a third loop leaves the fuel
goal open with the comparison spans and both inputs' length and byte
bounds.
