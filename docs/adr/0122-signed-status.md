# 0122. Check signed command results before conversion

Status: Accepted for the prototype

## Question

If `main` returns `-1`, does a native caller see 255? Can a helper
return `Ok(-1)` without taking the error branch?

```sh
rg -n 'Kind::Negative|sign_bit|signed_value|native_command' src
rg -n 'command_status_is|signed_int_uses' tests/packages.rs
rg -n 'fn read|folded' tests/library/signed-int.alu
```

Follow the [helper](../../tests/library/signed-int.alu) through its
match. Only the result of [main](0072-program-entry-points.md#results-and-exit-status)
crosses the command boundary. The signature alone cannot tell you
which values reach the [native adapter](../../src/adr_0039_native_backend/entry.rs).

## Decision

`Int` has the signed range of the target word. An unsuffixed negative
integer defaults to `Int`. An expected `i64` accepts either sign at
64 bits even on a 32-bit target. Write `-1i64` when the width needs
to be visible at the literal. Minus here belongs to the literal.
Comparisons require operands of the same type. Signed arithmetic
remains outside the [counter rules](0041-indexing-and-arithmetic.md).

Check the magnitude before forming the bit pattern. On a 32-bit
target, `-2147483648` fits and `2147483648` exceeds the positive
limit. Store the bits as a nonnegative integer in the solver so
`Ok(-1)` stays distinct from a failed result. The solver and interpreter
flip the target sign bit for ordering. The backend emits signed
constants for C comparisons.

After cleanup, a native command preserves 0 through 255 and reports
2 for any other value. In particular `-1` and 256 both fail. The
[WASI checks](../../tests/wasi.py) run both profiles with those two
values and 0, 1, 2 and 255. Only 0 succeeds. The adapter returns a
unit result and needs no exit import.
