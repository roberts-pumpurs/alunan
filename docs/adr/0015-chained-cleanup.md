# 0015. Chain a borrow with an explicit release

Status: Proposed

## Context

Can grep use `?` during a scan and still release the buffer on failure?
The [explicit cleanup rule](0014-explicit-cleanup.md) requires a release
or transfer on both paths. We want the source to name the release and
show when it happens.

## Proposal

Try a method called `using` that takes ownership, lends the resource to a
callback and runs a named release operation before returning the callback's
result. Start with a release that cannot fail.

```text
Buffer.new(alloc)?.using(Buffer.free, |buf| {
    let count = countMatches(buf)?
    Ok(count > 0)
})
```

Search for `Buffer.free`. The enclosing `using` call gives the release point.
It runs as soon as the callback returns. The first `?` exits the outer
function if allocation fails. The second exits only the callback, so
`using` gets the error and still owns the buffer. This example assumes the
outer function accepts the allocation and scan errors in the same error type.

## How the type checker can enforce it

The method can be an ordinary generic function. Here is the same operation
with the receiver written as the first argument.

```text
fn using<T, R, E, F>(
    mut owner: T,
    release: fn(T) -> Unit needs F,
    work: fn(&mut T) -> R needs E
) -> R needs E, F {
    let result = work(&mut owner)
    release(move owner)
    return move result
}
```

The caller supplies the result type `R`. Under the proposed
[callback lifetime rules](0080-callback-lifetimes.md), `R` must be
valid after the temporary borrow ends. Reject a callback that
returns a slice into the buffer or stores its borrow for later. The
callback can return a count or an owned error.
The [effect parameters](0001-typed-effects.md) include everything
the work and release functions require.

The compiler checks the body of `using` like any other function. Removing
the release leaves an owner unaccounted for. Calling it twice uses a moved
value. An existing binding needs an explicit move, as in
`using(move buf, Buffer.free, countMatches)`.

The callback must return control to `using` for the release to run.
Reject a callback whose effects allow a [raise](0049-typed-raise.md)
or [panic](0048-panic-recovery.md) to escape past the release.
The callback can catch the failure locally and return a `Result`.

In a Rust experiment with the same callback structure, the release ran
once on success and once on an early error in separate runs. Rust rejected
a borrowed slice escaping the callback and reuse of the moved buffer.
Alunan's additional check is that omitting the release must fail to compile.

## Alternative with the release written last

```text
Buffer.new(alloc)?
    .withBorrow(|buf| countMatches(buf))
    .finish(Buffer.free)
```

Here `withBorrow` returns a value containing both the owner and the work
result, even when the work failed. Its type could be `Pending<Buffer, R>`.
The caller must finish it or move it onward. Applying `?` directly to
`Pending` would be a type error. Only `finish` returns the work result.

The last line puts the release in execution order. It costs an extra type
and lets a caller separate the work and release across functions. Start
with `using` and compare the two spellings in a search with two buffers.

## Fallible cleanup

A file close that returns `Result<Unit, CloseError>` cannot satisfy the
`Unit` return type of `release`. Try a separate operation that returns
both outcomes. The caller must handle both under the
[unused value rule](0010-discard.md).

```text
let (readResult, closeResult) = File.open(path)?
    .usingChecked(File.close, |file| countFileMatches(file))
```

Test a read failure followed by a close failure. Verify one close attempt
and two observable errors. [`File.close` consumes the handle](0019-cleanup-ownership.md)
on both paths. The `usingChecked` method remains a proposal.

## Combining two results

Pass both results to [`finish`](0018-finish.md) to preserve both
failures. The proposed `.finish(Buffer.free)` method above runs a
release operation. The accepted library function takes the result of
a release that has already run.
