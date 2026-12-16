# 0056. Return separate mutable slices without repeating their ranges

Status: Accepted

## Context

Can a caller pass both results of `splitAt` to a writer? Can it read
the first byte of `left` when `mid > 0`? Search the signatures first.

```sh
rg -n 'fn splitAt|fn useBoth|left\.len|left\[0\]|from buffer' docs/adr/0056-slice-results.md
```

The two mutable references answer the first question. To answer the
second, look for a length promise or a guard at the read. A reader
can follow the body to see which bytes this implementation selects.
An ordinary caller can rely only on the checked contract.

## Decision

**Programmers should not have to repeat an implementation in its
signature to establish memory safety.** Use ordinary mutable
references for separate parameters and results.

```text
fn splitAt(buffer: &mut [u8], mid: AtMost(buffer.len()))
    -> (&mut [u8], &mut [u8]) {
    let n = buffer.len()
    (&mut buffer[0..mid], &mut buffer[mid..n])
}

fn useBoth(a: &mut [u8], b: &mut [u8]) -> Unit
```

The caller establishes the [bound on mid](0043-refinement-aliases.md).
The compiler checks both slices and their [separation](0055-disjoint-borrows.md)
on every return. Reject a body that returns overlapping mutable
views even if no caller uses both. A caller may pass both results
to `useBoth` without another check.

The [single borrowed input](0024-permission-aliases.md) supplies the
lifetime for both results. Plain `from buffer` states that dependency.
Reserve the borrowed argument through the last use of either result
or a derived view. If the caller passed a subrange, disjoint bytes
outside that argument stay available.

### When a caller needs more

Allow ordinary refinements on fixed-length slice views. Promise only
the facts callers need. For example, a library could give the first
result a length contract and leave the second unrefined.

```text
fn splitAt(buffer: &mut [u8], mid: AtMost(buffer.len()))
    -> ({ left: &mut [u8] | left.len() == mid }, &mut [u8])
```

Now `mid > 0` justifies `left[0]`. With the plain signature, check
`left.len() > 0` before that read. If neither a contract nor local
facts establish safety, reject the access. Never insert a hidden
check or require a handwritten proof.

Keep public guarantees explicit. The [compiler design](0036-compiler-architecture.md)
also requires declarations for private calls. [Automatic inference](../research/refinement-inference.md)
for private helpers remains an experiment. Inlining must never change
whether a call type-checks.

## Why postpone exact ranges?

Writing `from buffer[0..mid]` and `from buffer[mid..buffer.len()]`
would repeat both expressions in the body and give `from` a second
meaning. Leave that form out. Length and separation alone cannot
guarantee that the first result is the prefix. Test the order as
library behavior. Callers that need to retain access to a particular
part of the parent can take the direct slices themselves.

## Checks for the prototype

- Run the [split experiments](../research/split-contracts.md). Accept
  two independent results and reject a duplicated nonempty region.
- With `mid > 0`, reject `left[0]` under the plain signature. Accept
  the read after a local length check or with the length promise.
- Return the last `mid` bytes first. Both signatures allow it. A test
  splitting `abcdef` at two must catch the wrong order.
- Use the parent while only the second view is live. Reject a write
  inside the borrowed argument even when the body happens to leave
  that byte free. Repeat with the body in another compilation unit.

## Compiler checks

Run `cargo test --locked slice_results`. The [split program](../../tests/programs/split-result.alu)
passes a six-byte subrange to a function and binds both results
with `let (left, right)`. Both engines print `ab` and `cdef` before
the caller changes the bytes. A second implementation returns the
last two bytes first. It satisfies the same length contract and prints
`ef` and `abcd`. The test distinguishes the two orders.

The checker compares all 100 pairs of ranges in a three-byte array
with their byte sets. It rejects [overlap](../../tests/programs/split-result-overlap.alu)
even without a caller. The caller retains access to bytes outside the
argument. A shared view derived from `right` keeps the original
argument reserved through its last use.

## Returning named slices

Search [the named split](../../tests/programs/split-result-named.alu)
for `prefix`, `suffix` and `(b, a)`. The first function names both
slices before it returns them. The second forwards the pair. The third
reverses the order. The caller can still write `head[1]` because the
last signature promises the length of the second result.

The return lends both views at once. The compiler checks all 100
range pairs again with named slices. Returning a [parent with a
nonempty child](../../tests/programs/split-result-named-overlap.alu)
fails in either order. Two distinct empty ranges can coexist. Returning
the same exclusive binding twice would duplicate it, even when empty.

When a helper forwards a call, the checker starts with an unknown
length for each result it needs to prove. It assumes the callee's
declared bounds and checks the helper's promises. The compiler removes
these lengths before execution. The tests compare the generated C
and interpreter frame sizes with and without a forwarding promise.

## Imported slice results

In [the caller](../../tests/programs/split-result-import.alu), search
for `partition`. [The signature](../../tests/programs/support/partition.alu)
promises a two-byte first result at this call. The caller can write
`left[1]`. It can also write outside the argument while `suffix` is
live. [Writing inside the argument](../../tests/programs/split-result-import-conflict.alu)
has to wait until the last use of `suffix`.

Run `cargo test --locked slice_results_import`. Moving the first
result to the end of the input changes the printed suffix from
`cdef` to `abcd`. Both engines use the new body. The caller reuses
its arithmetic and borrow proofs. Overlapping the returned ranges
fails in the library. Removing the length promise fails in the caller.

Both files still compile in one invocation. Independent compilation
of library objects and general tuple values remain open.
