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

The proof establishes termination and a valid Boolean. To see the
limit, insert `if pattern.len() == 1 { return true; }` immediately
before `i += 1` in [`matches`](../../tests/programs/comptime.alu).
For `matches(b"a", b"a")` both engines return `true`. Change the
inserted `return true` to `break` and both return `false`. The loop
exits with `i` still zero, so the full-match test fails. Lean proves
totality in both cases. Proving the search finds every match requires
a separate specification.

The [occurrence specification](../../verification/Occurrence.lean)
requires the same result as a search over every valid offset. For the
modified program, export `matches` as the root. At both 32 and 64 bits
the following evaluation contradicts that specification on byte 97.

```lean
example : Subject.program.run 128 [.bytes [97], .bytes [97]] =
    some (.returned (.scalar .bool 0) []) := by decide +kernel
```

The [independent model](../../verification/MatchModel.lean) finds the
match at offset zero. The [proof for the original search](../../verification/Matcher.lean)
establishes agreement for every valid input.

The generator stops at a cycle within the update. A [shared decision](0264-shared-search-decisions.md)
uses a single proof for both incoming paths.

## Check

Run `cargo build --locked` and `python3 -Bu tests/obligations.py`.
At native and wasm32 widths, redirect the break to the inner header,
read at the pattern length or stall either increment. Each changed
graph must pass the graph check and fail the Lean proof.

Make both arms reach another decision before the break. Check both
paths use the same proof. Add a loop before the break and check that
the open obligation shows four comparison spans, both inputs’ length
and byte bounds and the goal for the execution fuel.
