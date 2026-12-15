# 0055. Borrow separate bytes of one buffer

Status: Accepted

## Context

Can grep keep a prefix while reading into the same array? Compare
this example with the whole-array read in the [pilot](../../examples/grep.alu).

```sh
rg -n 'Input\.read|&mut chunk|prefix|used <|inspect' examples/grep.alu docs/adr/0055-disjoint-borrows.md
```

```text
let n = chunk.len()
if used < n {
    let prefix = &chunk[0..used]
    let count = Input.read(&mut chunk[used..n])?
    inspect(prefix)
    // Continue with count bytes in the suffix.
}
```

The first byte the handler may write is `used`. A nonempty prefix
ends at byte `used - 1`. Replacing the
suffix with `&mut chunk` would let a handler overwrite the prefix.
Follow the endpoints, any assignments to them and the last use of
each view. A search for the buffer name alone misses derived views.

## Decision

Allow simultaneous borrows of individual bytes and contiguous ranges
of built-in byte arrays and byte slices. Two shared views may overlap.
If either view is mutable, the compiler must prove that the two
independently usable views cannot access a common byte.

```text
let n = buffer.len()
if i < n && j < n && i != j {
    let a = &mut buffer[i]
    let b = &mut buffer[j]
    swap(a, b)
}
```

Check [bounds](0041-indexing-and-arithmetic.md) at each borrow. Use
[established comparisons](0054-borrow-conditions.md) to prove separation
automatically. Here `i != j` separates the bytes. A guard of
`i < j && j < n` also suffices. Check the values at each borrow.
Assigning `j = i` between the two borrows invalidates the first guard's
guarantee about the second index.

For valid half-open ranges `a..b` and `c..d`, a conflict on bytes
requires all four conditions below.

```text
a < b && c < d && a < d && c < b
```

Adjacent ranges are separate. An empty view covers no bytes, even
inside another view. It still depends on live, stable storage. Keep
the owner alive and prevent reallocation until the view's last use.

## Borrow and access a byte

Which bytes can [the swap](../../tests/programs/byte-swap.alu)
change? Find its writes, then follow both arguments to the index
guard. The [first-byte example](../../tests/programs/first-byte.alu)
uses the same operations on the start of a slice.

```sh
rg -n -F -e '.*' -e '.ptr' -e 'swap(' -e '&mut data[' tests/programs/{byte-swap,first-byte}.alu
```

```alunan
fn swap(a: &mut u8, b: &mut u8) -> Unit {
    let old = a.*;
    a.* = b.*;
    b.* = old;
}
```

Use `&data[i]` for a shared reference and `&mut data[i]` for an
exclusive one. For a proven nonempty byte array or slice, `data.ptr`
borrows its first byte. A writable array or mutable slice gives
`&mut u8`. A shared view or immutable array gives `&u8`. This reserves
only byte zero of the view. A caller can still write outside it.
The compiler must prove the bound when the borrow begins, even if
the reference is never read. The reference has no pointer arithmetic.

Passing `a` passes the reference. Reading `a.*` copies the byte.
Writing `a.* = value` requires `&mut u8`. An assignment to `a` alone
cannot change the byte. The compiler never follows a reference to
find a method. The [syntax comparison](../research/byte-access.md)
covers the alternatives and the generated code.

## What the checker must preserve

- Check each new access against every conflicting [live borrow](0012-ownership.md).
  Include derived views. Borrow only the requested bytes. Creating a
  temporary exclusive borrow of the entire parent for the second
  access would itself conflict with the first.
- Compare offsets in the original storage. Byte zero of a view into
  `buffer[2..6]` aliases byte two of `buffer`. Different variable
  names or unequal local indices cannot establish separation.
- Reject a conflicting or unproved access at compile time. Show the
  earlier borrow, the new access and the later use that keeps both
  live. Distinguish missing bounds from possible overlap. Require no
  proof annotations and insert no runtime check.
- Keep generic arrays and user-defined indexing outside this rule.
  Two indices passed to a method could select the same storage.
  [ADR 0056](0056-slice-results.md) covers what the caller can
  learn about returned views.

## Checks for the prototype

Run the [byte-range experiment](../research/disjoint-borrows.md).
Accept the separate indices, adjacent halves, mixed prefix and suffix,
and interior empty view. Reject overlapping writes, an out-of-bounds
empty view and a write through the parent that can touch a live view.
Reject a release before the last use of an empty view. After the last
use, allow access to the parent again.

Check that the [native backend](0039-native-backend.md) preserves the
original guards and emits no extra overlap test. Verify both writes
against the original allocation.
