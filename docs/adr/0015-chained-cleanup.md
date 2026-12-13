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

The caller supplies the result type `R`. It must be valid after the temporary
borrow ends. Reject a callback that returns a slice into the buffer or
stores its borrow for later. The callback can return a count or an owned
error. The [effect parameters](0001-typed-effects.md) include everything
the work and release functions require.

The compiler checks the body of `using` like any other function. Removing
the release leaves an owner unaccounted for. Calling it twice uses a moved
value. An existing binding needs an explicit move, as in
`using(move buf, Buffer.free, countMatches)`.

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
and two observable errors. The file API must specify who owns the handle
after a failed close before we can settle this interface.

## Combining two results

Once both operations have run, a library function can combine their
results. Here `File.close` consumes the handle even on failure. This
example assumes that contract for the file API.

```text
type GrepError = OpenError | FinishError<Int, ReadError, CloseError>

fn searchFile(path: &Path) -> Result<Int, GrepError> needs Fs {
    let file = File.open(path)?
    let count = countFileMatches(&file)
    let closed = File.close(move file)
    Ok(finish(move count, move closed)?)
}
```

Search for `File.close` and check for a `?` between acquisition and
release. Here `count` holds the entire `Result<Int, ReadError>`, so a
failed read still reaches close. The final `?` can propagate either
operation's failure into [the union](0017-union-types.md). On success
it yields an `Int`, which the caller wraps in `Ok`.

Try a named enum for the result of a failed `finish` call.

```text
enum FinishError<T, W, C> {
    Work(W),
    Cleanup(T, C),
    Both(W, C),
}

fn finish<T, W, C>(work: Result<T, W>, cleanup: Result<Unit, C>)
    -> Result<T, FinishError<T, W, C>>
```

| Work | Cleanup | Expected result |
| --- | --- | --- |
| `Ok(7)` | `Ok(())` | `Ok(7)` |
| `Err(r)` | `Ok(())` | `Err(FinishError.Work(r))` |
| `Ok(7)` | `Err(c)` | `Err(FinishError.Cleanup(7, c))` |
| `Err(r)` | `Err(c)` | `Err(FinishError.Both(r, c))` |

Why name the cases? Consider the alternative
`W | CleanupFailure<T, C> | Both<W, C>`. Suppose the work itself closes
another file and returns `W = CleanupFailure<Int, CloseError>`. If the
outer operation also uses `Int` and `CloseError`, the union counts the
first two cases as one type. The caller loses which close failed.
The enum preserves that distinction at the cost of matching `Work`
to reach the original error.
