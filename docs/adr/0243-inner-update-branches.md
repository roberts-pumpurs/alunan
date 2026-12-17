# 0243. Prove branches in a byte search update

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

When can `matchesPairs` read a second byte from each input and advance
by two? What makes the search progress when that comparison fails?

```sh
rg -n 'fn matchesPairs|i \+ 1|i \+=' tests/programs/obligations.alu
rg -n 'window_update|window_block|window_induction|theorem increasing' src/adr_0110_verification
target/debug/alunan dump-lean --item matchesPairs tests/programs/obligations.alu
target/debug/alunan prove-lean --item matchesPairs tests/programs/obligations.alu
```

Follow the two branches of `&&` in the exported graph. The length
test and the byte comparison share a false successor. The generated
proof checks that successor twice, once with each reason for taking it.
Use the instruction spans to match both steps to the same `i += 1`.

## Decision

Read the counters from the [loop guards](../../src/adr_0110_verification/obligations/counted.rs).
A single addition no longer identifies the inner update. After the
[first byte matches](0215-byte-search-totality.md), follow each comparison
until the path returns or jumps back to the inner header. Lean executes
the exported instructions in order. A return must produce a valid
result, as it does for an [entry guard](0233-entry-guards.md).

For a second read, the true branch gives `i + 1 < pattern.len()`.
The outer guard gives `start + pattern.len() ≤ line.len()`.
Together they justify both reads and the addition of two. If either
test fails, the first byte's bound still justifies adding one.

The [induction hypothesis](../../src/adr_0110_verification/induction.lean)
accepts any next index `j` with `i + 1 ≤ j < 2^bits`. The distance to
the word limit decreases. Each path must also restore
`j ≤ pattern.len()` before Lean can use the inner hypothesis.
The proof establishes termination and a valid Boolean. It does not
specify which inputs match.

Allow a shared sequence of jumps, but stop if a path cycles or the
generator would expand the same decision twice. This limits duplication
in the proof. [ADR 0252](0252-nested-search-break.md) reuses the
enclosing proof when a `break` reaches the full-match test.

## Check

Run `python3 -Bu tests/obligations.py`. At native and wasm32 widths,
prove the two steps and the single-byte early return from ADR 0233.
Stall either step, advance by three, weaken the second length check,
use the pattern length as either index or return an uninitialized
Boolean. Each graph must pass the graph check and fail the proof.

Replace the early return with `break`. Require a proof at both widths.
Then make both arms reach another decision. Check all three comparison
spans, the fuel goal and both inputs' length and byte bounds.
