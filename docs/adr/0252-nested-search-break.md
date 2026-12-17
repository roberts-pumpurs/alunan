# 0252. Prove a break in a nested byte search

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

In `scan`, why can `if pattern.len() == 1 { break; }` leave `i` unchanged?
Which counter advances if the full-match test fails?

```sh
rg -n 'fn matches|while|if i ==|start \+=' tests/programs/comptime.alu
rg -n 'renamed =|reversed_|guarded =|early =|breaking =|unsupported =' tests/obligations.py
rg -n "window_update|check != mismatch|case'|all_goals|next_window" src/adr_0110_verification/obligations/{counted.rs,window_bytes.lean}
```

The test builds `scan` from `matches`. Follow the replacements to see
the reversed operands and the branch that replaces the
[early return](0243-inner-update-branches.md). The graph has no
`break` instruction. Follow the jump at the source span of `break`
to the equality test after the inner loop.

## Decision

Use the block that both inner guard failures reach as the end of the
update. When [the generator](../../src/adr_0110_verification/obligations/counted.rs)
reaches that block, it has emitted the steps up to and including the
jump. Lean's `case'` leaves the resulting goal open with the facts
from that branch. The [full-match proof](../../src/adr_0110_verification/obligations/window_bytes.lean)
runs on each open goal. This shares the proof text, but a reader must
trace the incoming jumps to see which paths `all_goals` covers.

A full match returns a Boolean. Otherwise `start` advances by one.
On the break path, the inner guard gives `i < pattern.len()`, so
the pattern has at least one byte. The outer guard then gives
`start < line.len()`, enough to rule out overflow. Only a jump back
to the inner header requires a larger `i`. A return still has to
produce a valid result.

The proof establishes termination and a valid Boolean. It does not
say whether the search finds a match. The generator still stops at
a cycle within the update or a decision it would have to expand twice.

## Check

Run `cargo build --locked` and `python3 -Bu tests/obligations.py`.
At native and wasm32 widths, redirect the break to the inner header,
read at the pattern length or stall either increment. Each changed
graph must pass the graph check and fail the Lean proof.

Make both arms reach another decision before the break. Check that
the open obligation shows the three comparison spans, both inputs'
length and byte bounds and the goal for the execution fuel.
