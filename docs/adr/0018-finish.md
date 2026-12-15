# 0018. Combine work and cleanup results with `finish`

Status: Accepted

## Context

If grep fails to read a file and then fails to close it, can the caller
see both errors? Search for `File.close` to find the release and
`FinishError.Both` to find code that handles both failures. Follow the
two arguments to `finish` to identify the operations that produced them.

## Decision

Use the standard library function `finish` to combine two completed
operations. The caller runs cleanup before calling `finish`. The function
takes ownership of both results and returns one result.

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

`Cleanup` preserves the successful value. If that value owns a buffer,
the caller still has to [release or transfer it](0014-explicit-cleanup.md)
on the error path. `Both` stores the work error first and the cleanup
error second, even when both have the same type.

## Reading the call site

[`File.close` consumes the handle](0019-cleanup-ownership.md) even on
failure. Neither error case gives the caller a file to close again.

```text
type GrepError = OpenError | FinishError<Int, ReadError, CloseError>

fn searchFile(path: &Path) -> Result<Int, GrepError> needs Fs {
    let file = File.open(path)?
    let count = countFileMatches(&file)
    let closed = File.close(move file)
    Ok(finish(move count, move closed)?)
}
```

If opening fails, the first `?` returns an `OpenError` before the caller
owns a file. The binding `count` holds the entire `Result<Int, ReadError>`,
so a failed read still reaches `File.close`. The final `?` propagates
`FinishError<Int, ReadError, CloseError>` into the
[`GrepError` union](0017-union-types.md). On success it yields an `Int`,
which `searchFile` wraps in `Ok`.

## Why use an enum inside a union?

Consider the alternative
`W | CleanupFailure<T, C> | Both<W, C>`. Suppose the work itself closes
another file and returns `W = CleanupFailure<Int, CloseError>`. If the
outer operation also uses `Int` and `CloseError`, the union counts the
first two cases as one type. The caller cannot tell which close failed.
The enum preserves that distinction at the cost of matching `Work`
to reach the original error.

## Checks for the prototype

1. Run the four cases in the table. After a successful open, expect one
   close attempt in each case.
2. Use `IoError` for both failures. Inject distinct errors and check that
   `Both` preserves their order and payloads.
3. Return an owned buffer from the work and fail cleanup. Reject a caller
   that drops the buffer from `Cleanup` without releasing or transferring it.

## Count results

The [count program](../../tests/programs/work-count.alu) returns
`Result<Int, ReadError>` alongside an independent cleanup result.
It uses a fixed cleanup failure to check that the caller can still
inspect the count. It does not open a file or combine the results.

Run `cargo test --locked work_count`. Both engines preserve 7 and
the largest positive `Int` on the 64-bit target through a typed
attempt, `?`, a pair and a match. The checker rejects an out-of-range
literal inside `Ok` and an [implicit conversion from usize](../../tests/programs/work-wrong-count.alu).
