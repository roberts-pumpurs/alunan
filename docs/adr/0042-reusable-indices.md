# 0042. Reuse a checked byte index as a refined integer

Status: Accepted

## Context

Can grep use an index from the last read after refilling the same array?
Search the [pilot](../../examples/grep.alu).

```sh
rg -n 'Input.read|end < n|chunk\[|end \+=' examples/grep.alu
```

Follow `n` to the loop guard. The array has 8,192 slots. If the read
filled three, `chunk[5]` is within the array but outside the new input.
The guard establishes the stronger fact that grep needs. Each iteration
of the outer loop gets a fresh count and starts scanning at zero.

## Decision

Keep the guard in grep. When a caller wants to validate an offset once
and pass it to several helpers, offer an ordinary library function.
The names are provisional.

```text
fn checkIndex(raw: usize, limit: usize)
    -> Result<{ i: usize | i == raw && i < limit }, BoundsError> {
    if raw < limit {
        return Ok(raw)
    }
    Err(BoundsError.OutOfRange)
}

fn byteAt(bytes: Bytes, i: { j: usize | j < bytes.len() }) -> u8 {
    bytes[i]
}

fn sameColumn(left: Bytes, right: { b: Bytes | left.len() <= b.len() }, raw: usize)
    -> Result<Bool, BoundsError> {
    let i = checkIndex(raw, left.len())?
    Ok(byteAt(left, i) == byteAt(right, i))
}
```

The caller of `sameColumn` establishes the length relationship. Inside
the function, one comparison checks the requested column. The success
type says which column came back. Without `i == raw`, returning zero
for every valid request would satisfy the bound on any nonempty slice.

At the second call, the checker combines `i < left.len()` with
`left.len() <= right.len()`. It checks the body of `byteAt` once
against its signature. Remove the length relationship and the second
call must fail to compile. Searching for `checkIndex` finds the runtime
check. To see why both calls succeed, follow the three signatures.

Use the [ordinary scalar copy rules](0013-moves-and-copies.md).
The result of `?` occupies one `usize`. The bound adds no field,
borrow or runtime comparison. A helper returning plain `usize` gives
its caller no promise about the bound. State the relationship in
the [result type](0034-general-refinements.md) when callers need it.

## What survives a refill?

Suppose `checkIndex(5, n)` succeeded with `n == 8`. The next read
returns `next`. After the old borrows end, take a fresh view of
`&chunk[0..next]`.

- If `next == 3`, reject a read at 5 through the new view.
- If `next == 8`, the offset fits. The byte at 5 can have changed.
- If all we know is `next <= chunk.len()`, require evidence that
  `5 < next`. A guard on the new count suffices.

A saved integer keeps its relationship to the old count. Changing a
variable creates a new value for the checker to track. This also applies
to `i += 1`. The old bound alone permits the new value to equal the
length, which is a valid [slice endpoint](0041-indexing-and-arithmetic.md)
but an invalid byte index.

If a caller needs the original matching bytes, return a [borrowed
slice](0025-bytes-and-text.md). The borrow prevents a refill before
the last use. A numeric bound alone says nothing about a match or
a UTF-8 boundary.

## Bounds and collection identity

For a fixed limit, the existing syntax works.

```text
type ChunkIndex = { i: usize | i < 8192 }
```

That type describes a slot in the array. It cannot establish `i < n`
after a short read. Use the actual count as the bound. A
[refinement alias](0043-refinement-aliases.md) can express this
requirement as `IndexBelow(n)`.

An index tied to one particular slice would reject the second call
in `sameColumn` even for equal lengths. Let libraries require a
separate identity when the origin of a position matters. Keep that
restriction out of ordinary byte indexing.

## Checks for the prototype

1. For a four-byte slice, expect `Err` at 4 and `Ok(3)` at 3.
   Expect `Err` at 0 for an empty slice. Change `Ok(raw)` to `Ok(0)` and
   require a diagnostic about the missing equality.
2. Compare column 1 of `b"ax"` and `b"ayz"`. Expect false. Inspect
   the generated C for one bounds comparison inside `sameColumn`
   and none inside `byteAt`.
3. Remove the relationship between the lengths. Reject the second
   call even if both slices happen to be equal in length at runtime.
   Add a guard inside `sameColumn` that returns an error if
   `right.len() < left.len()`. Accept both reads again.
4. Repeat the refill cases. Separately reject a refill while the
   caller still needs a borrowed match.

## Compiler checks

Run `cargo test --locked reusable_indices`. The [column comparison](../../tests/programs/reusable-indices.alu)
defines both helpers in Alunan. The generated C compares the index to
the limit once in `checkIndex`. The caller tests the result tag and
passes the same integer to both reads. The test runs both engines.

The [refill program](../../tests/programs/refill-index.alu) fails at
`line[i]`. Adding a guard on `next > 5` suffices because the successful
result equals 5. Removing `i == raw` from the alias makes that guard
insufficient. The incremental test compares the diagnostic with a clean check.
