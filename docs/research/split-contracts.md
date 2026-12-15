# What can a caller know about the two results of splitAt?

Can a caller write through both results at once? Can it still use
`buffer[0]` after its last use of `left` while `right` is live?
Search for the contract and the last use of each view.

```sh
rg -n 'fn splitAt|from buffer|left\.len|buffer\[0\]|useBoth' docs/research/split-contracts.md
```

[ADR 0055](../adr/0055-disjoint-borrows.md) covers the direct borrows
inside the function. The following options concern what survives
across a call. They remain open.

## A. Two exclusive results

```text
fn splitAt(buffer: &mut [u8], mid: AtMost(buffer.len()))
    -> (&mut [u8], &mut [u8]) {
    let n = buffer.len()
    (&mut buffer[0..mid], &mut buffer[mid..n])
}

fn useBoth(a: &mut [u8], b: &mut [u8]) -> Unit

let (left, right) = splitAt(&mut buffer, mid)
useBoth(left, right)
```

The example assumes the caller has established `mid <= buffer.len()`.
[`AtMost`](../adr/0043-refinement-aliases.md) allows both ends, including
an empty input. The implementation uses two ordinary slices. The
compiler checks their bounds and separation at every return.

The same [exclusivity rule](../adr/0012-ownership.md) works in both
directions. The caller of `useBoth` must supply separate mutable
views. The implementation of `splitAt` must supply separate mutable
results. A call to `useBoth` needs no second overlap test. A helper
that returns the same nonempty range twice fails in its own body.

There is only one borrowed input, so both results can use the existing
[lifetime inference](../adr/0024-permission-aliases.md). Writing
`from buffer` twice would make the dependency explicit. It would
still say nothing about which bytes each result selects. A caller
that only knows A must keep the original exclusive argument reserved
through the last use of either result or a view derived from it.
It can use both results independently in the meantime. If the
caller passed only a subrange, the reservation covers that argument.
Disjoint bytes outside it stay available.

## B. Promise the lengths

Use the [refinement syntax](../adr/0034-general-refinements.md)
on each tuple element. This example proposes applying it to mutable
views with fixed lengths.

```text
fn splitAt(buffer: &mut [u8], mid: AtMost(buffer.len()))
    -> (
        { left: &mut [u8] | left.len() == mid },
        { right: &mut [u8] | right.len() == buffer.len() - mid }
    )
```

Now `mid > 0` justifies `left[0]` without a second guard. The input
length is fixed for this call and subtraction fits because of
`AtMost`. The two lengths still leave the order open.

| Input `abcdef`, split at 2 | First result | Second result | Separate? | Lengths 2 and 4? |
| --- | --- | --- | --- | --- |
| Expected split | `ab` | `cdef` | Yes | Yes |
| Take the last two bytes first | `ef` | `abcd` | Yes | Yes |
| Overlap the first two bytes | `ab` | `abcd` | No | Yes |

The second row is a safe implementation that would break a caller
expecting a prefix. It also shows why the caller cannot touch byte
zero through the parent while only the second view is live.

## C. Name the exact ranges

```text
fn splitAt(buffer: &mut [u8], mid: AtMost(buffer.len()))
    -> (
        &mut [u8] from buffer[0..mid],
        &mut [u8] from buffer[mid..buffer.len()]
    )
```

This would extend `from`. A range would promise a view of those exact
positions in that input, in order, even when other bytes have identical
contents. Plain `from buffer` would retain its lifetime meaning. The
compiler could derive lengths from the endpoints and reject the
second row above. It must check the promised ranges on every return,
including which storage supplied them.

One additional policy becomes possible. Suppose `mid > 0`, the last
use of `left` and all its derived views has passed, and only `right`
remains live. The caller could write `buffer[0]` because the signature
excludes that byte from `right`. At `mid == 0` that write can conflict.
Allowing this earlier reuse would require tracking which part of the
original argument remains borrowed. An exact result contract can
still be useful if the language reserves the whole argument.

I recommend A as the general rule. For `splitAt`, I prefer C over B
if we want the compiler to check the order. The extra syntax has a
specific cost. Readers must distinguish a lifetime dependency from
an exact range, and the compiler must carry the input's identity and
offsets through calls. Until then, a caller that needs precise access
can spell the two slices directly. Keep inlining irrelevant to which
programs compile.

## Reproduce the checks

```sh
uv run --script docs/research/split_contracts.py
rustdoc --edition=2024 --test docs/research/split-contracts.md
```

The [interval model](split_contracts.py) checks 11 claims with Z3.
It assumes both results are contiguous views into the same input,
a stronger premise than a lifetime alone. Even with that premise,
lengths and separation leave the order open. Adding the condition
that the first view ends at or before the second starts proves the
exact endpoints. The model tests arithmetic, not reference lifetimes,
storage identity or a proposed parser.

I also tested the ordinary signature with Rust 1.96.1. Both results
can be passed to another function. After their last use, the caller
can write through the parent again.

```rust
fn split_at(buf: &mut [u8], mid: usize) -> (&mut [u8], &mut [u8]) {
    buf.split_at_mut(mid)
}
fn fill_both(a: &mut [u8], b: &mut [u8]) {
    a.fill(b'x');
    b.fill(b'y');
}
let mut buf = *b"abcdef";
let (a, b) = split_at(&mut buf, 2);
fill_both(a, b);
buf[0] = b'z';
assert_eq!(&buf, b"zxyyyy");
```

Swapping the order of the regions still type-checks with this
signature and produces the expected lengths.

```rust
fn rotated(buf: &mut [u8], mid: usize) -> (&mut [u8], &mut [u8]) {
    let (a, b) = buf.split_at_mut(buf.len() - mid);
    (b, a)
}
let mut buf = *b"abcdef";
let (a, b) = rotated(&mut buf, 2);
assert_eq!(a, b"ef");
assert_eq!(b, b"abcd");
```

Returning the same nonempty region twice fails at the definition.

```compile_fail,E0499
fn duplicate(buf: &mut [u8]) -> (&mut [u8], &mut [u8]) {
    (&mut buf[0..1], &mut buf[0..1])
}
```

Using the parent too early fails at the call site, even when the
first result is dead and the implementation split at two.

```compile_fail,E0506
let mut buf = *b"abcdef";
let (left, right) = buf.split_at_mut(2);
left.fill(b'x');
buf[0] = b'z';
right.fill(b'y');
```
