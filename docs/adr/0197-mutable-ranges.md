# 0197. Preserve neighboring bytes across mutable slice calls

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

When a helper writes to two adjacent slices of one array, can the
second return overwrite the first write or change either end?

```sh
rg -n 'adjacent|nestedRange|emptyRange' verification/ranges.alu
target/debug/alunan dump-lean --machine --item adjacent verification/ranges.alu
rg -n 'Region|suspend|restoreRange|Frame.restore' verification/Alunan.lean
```

Follow both slice operands to the same array slot. In `adjacent`, the
helper writes positions one and three. The caller must still read seven
at positions zero, two, four and five.

## Decision

Represent a mutable view by its base slot and absolute half-open range.
Resolve a nested slice relative to its immediate parent and check its
bounds there. Reads select the current bytes. Stores update the base.

On a call, check that every pair of mutable arguments from the same
base has disjoint ranges. Empty ranges touch no bytes. Distinct slots
alone cannot establish disjointness. This check belongs to the Lean
machine. The native compiler still checks loans before execution.

Move [whole arrays](0196-mutable-call-loans.md) as before. For a slice,
give the child the selected bytes and keep the base and offsets in the
suspended caller. On each return, including errors, recover the argument
slots from the call. Check the length and replace each range in the
latest base. Using the original base twice would lose the first write.
The suspended frame retains a copy of the old bytes until return, so
inspect the active child to see writes in progress.

## Check

Run `python3 -Bu tests/lean.py`. The [range proof](../../verification/RangeChecks.lean)
covers arbitrary in-bounds replacements of equal length. It establishes
the new contents, unchanged total length, prefix and suffix. Compare
Lean, the interpreter and native code on adjacent, nested and empty
ranges and on `partialError` in [loans.alu](../../verification/loans.alu).
Change one endpoint so distinct arguments overlap. The machine must
stop before it enters the helper.
