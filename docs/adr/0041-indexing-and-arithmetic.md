# 0041. Require bounds for ordinary byte reads and offset arithmetic

Status: Accepted

## Context

Can grep read past the last byte while checking the final possible
match? Search the [pilot](../../examples/grep.alu).

```sh
rg -n 'fn matches|pattern.len|line\[|start \+=|i \+=' examples/grep.alu
```

Follow the early return, both loop conditions and the order of the
operands of `&&`. To understand the last increment, follow the return
on a match too. The [matcher experiment](../research/indexing.md)
checks these paths without annotations.

## Decision

Start with borrowed byte slices and unsigned offsets. A successful
compile gives these guarantees in both debug and release builds.

- `bytes[i]` yields a byte. Every path to the read establishes
  `i < bytes.len()` for the current slice and unsigned index.
- `&bytes[start..end]` requires `start <= end <= bytes.len()`. An
  empty range at the end is valid. [UTF-8 text](0025-bytes-and-text.md)
  keeps its separate boundary rules.
- Ordinary unsigned `+`, `-` and their assignment forms require the
  mathematical result of each operation to fit the destination type.
  Check intermediate results too. Wrapping must be explicit, for
  example `wrappingAdd(a, b)`. The compiler still has to prove that
  a wrapped index is in bounds.

Use facts from [control flow and contracts](0034-general-refinements.md).
Keep the runtime guard the programmer wrote. Add no hidden trap or
fallback branch. Reject an unproved requirement at its source location.
Show which bound is missing and distinguish a counterexample from an
inconclusive check. Require no proof scripts.

### When the offset comes from input

```text
fn byteOrZero(bytes: Bytes, i: usize) -> u8 {
    if i < bytes.len() {
        return bytes[i]
    }
    0
}
```

The compiler need never know the value of `i`. The guard justifies
the read. Changing `<` to `<=` admits the first invalid index.

When the caller wants an error, provide fallible library operations.
The spellings here are provisional.

```text
fn checkedAdd(a: usize, b: usize) -> Result<usize, Overflow>
fn getByte(bytes: Bytes, i: usize) -> Result<u8, BoundsError>

fn readAt(bytes: Bytes, base: usize, offset: usize)
    -> Result<u8, Overflow | BoundsError> {
    let i = checkedAdd(base, offset)?
    let byte = getByte(bytes, i)?
    Ok(byte)
}
```

Successful addition proves the sum fits `usize`. It can still exceed
the slice length. Each `?` follows the existing [error boundary](0016-typed-blocks.md)
and [union rules](0017-union-types.md). An agent can search for
`checkedAdd` and `getByte` to find these runtime checks. To find checks
written as ordinary branches, the reader still has to follow guards.

### Costs and checks

A correct program can fail to compile if the checker loses a
relationship between variables. The [two-counter example](../research/automatic-refinements.md#why-two-counters-are-harder-to-check)
shows one case. A programmer can make the relationship explicit in
ordinary code or use a fallible operation. Keep the extra checks
visible to the reader.

- Accept the original matcher. Reject each unsafe edit in the
  [experiment](../research/indexing.md). Keep a behavior test for
  `matches(b"bark", b"ark")` to catch a skipped final offset.
- Check empty slices, the last byte and the first invalid index.
  Reject a reversed range. Verify the generated C keeps the explicit
  guard and adds no second bounds test.
- For `readAt`, distinguish `MAX + 1` from a representable sum equal
  to the slice length. Verify both errors reach the correct boundary.
- Keep signed arithmetic open.
  [ADR 0166](0166-unsigned-products.md) covers unsigned multiplication.
  [ADR 0156](0156-unsigned-division.md) covers unsigned division and remainder.
  [ADR 0114](0114-unsigned-bits.md) specifies unsigned shifts and conversions. [ADR 0061](0061-constraint-checking.md) selects Z3 for unresolved
  arithmetic. The pilot needs no new syntax for these checks.

## Compiler evidence

Run `cargo test --locked -- checked_offsets reject_unsafe_edits`.
The [guarded read](../../tests/programs/guarded-byte.alu) emits one
comparison, one conditional branch and one byte load in `byteOrZero`.
Changing [the guard to `<=`](../../tests/programs/guarded-byte-past-end.alu)
fails at the read. The interpreter and sanitized native program agree
at zero, the last byte, the end and beyond the end.

The [fallible reads](../../tests/programs/checked-offsets.alu) report
`overflow` for `MAX + 1` and `bounds` for a sum equal to the slice length.
The checker rejects `n + 1 - 1` at the addition and `n - 1 + 1` at the
subtraction for unrestricted `n: usize`.

## Fixed-width counters

Which addition could overflow after changing a field from `u64` to
`u32`? In [the counter example](../../tests/programs/fixed-width.alu),
search for `LineNumber`, `line.value +=` and `Below`. The update
starts at 4,294,967,294. The helper accepts any value strictly below
4,294,967,295. [Allowing equality](../../tests/programs/fixed-width-overflow.alu)
makes the next addition unsafe.

A decimal literal takes its width from the expected scalar type.
Write `1u32` or `1u64` when no type supplies the width. An unannotated
decimal still defaults to `usize`. Variables retain their types even
when two widths occupy the same number of bytes on the target.
[Using an index as a user ID](../../tests/programs/fixed-width-mixed.alu)
fails at the initializer.

Run `cargo test --locked fixed_width`. The tests cover maxima, intermediate
overflow, mutable bounds, result propagation, union tags and termination.
Changing only the parameter and result widths invalidates a cached proof.
The native backend uses `uint32_t` and `uint64_t`. The interpreter stores
scalars in a machine word on the supported 64-bit target.

## Checked and wrapping addition

In [the addition example](../../tests/programs/fixed-add.alu), search
for `checkedAdd(a, b)?`. Only the success path reaches `a + b`.
[Discarding the result without propagation](../../tests/programs/fixed-add-unchecked.alu)
allows overflow to reach the next addition and fails to compile.

Both operands must have the same type. Adding one to 4,294,967,295
returns `Err(Overflow)` for `u32` and `Ok(4294967296)` for `u64`.
With `wrappingAdd`, the respective answers are zero and 4,294,967,296.
The checker uses the same width when proving a bound on the result.

Run `cargo test --locked fixed_add`. The interpreter and native code
under sanitizers compare both operations with Rust's `overflowing_add`
for 49 pairs at each width. Changing a wrapped zero from `u32` to
`u64` invalidates the proof even if the source operands stay the same.

## Subtraction assignments

Which guard protects the reverse scan in [subtract-assign.alu](../../tests/programs/subtract-assign.alu)?
Search for `i -=`. The loop starts at the slice length and checks
`i > 0` before subtracting one. The new index is below the length.
An empty slice skips the loop. Changing the step to two makes the
subtraction unsafe for a one-byte slice.

Both `+=` and `-=` check the result at the width of the destination.
They accept local counters, captured counters, writable fields and
exclusive field references such as `left.*`. Updating a refined field
must preserve its bound. The native backend emits one subtraction for
each `-=`. It adds no runtime underflow test.

Run `cargo test --locked subtract_assign` for the reverse scan,
a balance at the maximum `u32`, subtraction of the maximum `u64`,
[an unguarded charge](../../tests/programs/subtract-assign-underflow.alu)
and a loop that [undoes its own increment](../../tests/programs/subtract-assign-stalled.alu).
