# 0233. Prove early returns before a loop

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Why can `guardedCount` subtract `limit` from `start` on its first
return? What proves termination when the comparison fails?

```sh
rg -n 'fn guardedCount|start - limit' tests/programs/obligations.alu
rg -n 'entry_guards|comparison|cases decision|apply finish' src/adr_0110_verification/obligations
target/debug/alunan prove-lean --item guardedCount tests/programs/obligations.alu
```

Run `dump-lean` with the same arguments. Follow the branch to the
subtraction in one block and the counter initialization in the other.
Lean expresses `start > limit` as `limit + 1 ≤ start`. Match the
argument slots to the parameters to read that inequality in the proof.

## Decision

Start the [loop proof](../../src/adr_0110_verification/obligations/counted.rs)
at the block that jumps to the first loop header. To reach that block,
follow a chain of comparisons from the function entry. Each comparison
has one arm that returns directly. Stop if a block repeats or neither
arm returns. Skip the chain when the entry already jumps to the header.

For each [guard](../../src/adr_0110_verification/obligations/entry.lean),
Lean executes the exported instructions and splits on the comparison.
For `!=`, the false case of equality takes the true branch in the graph.
Use the branch fact to check the early return, including arithmetic and
the result bound. Keep the opposite fact for the rest of the proof.
The loop induction starts with the actual slots left by those steps.

This covers the empty-pattern case left open in
[the nested byte search](0215-byte-search-totality.md). An empty
pattern returns immediately. The next guard rules out a pattern
longer than the line. Its remaining branch justifies the subtraction
at the outer header. The proof checks that each path returns a valid
Boolean. [Occurrence](0100_formal_verification/0103-obligations.md)
still needs a separate specification.

## Check

Run `python3 -Bu tests/obligations.py`. At native and wasm32 widths,
prove both functions. Reverse the subtraction guard, return an
uninitialized Boolean, reverse the length check, read at the end of
the pattern, or stall a counter. Each changed graph must pass the
graph check and fail the proof. In `tick`, the `delay != 0` guard
justifies `delay - 1` before the [counter reset loop](0210-lexicographic-descent.md).

[ADR 0243](0243-inner-update-branches.md) covers the branch inside
the inner update. Replace its early return with `break` to see the
remaining obligation. Check the spans of both comparisons, the fuel
goal and both inputs' length and byte bounds in the diagnostic.
