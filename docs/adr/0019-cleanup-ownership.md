# 0019. Show what survives failed cleanup in the return type

Status: Accepted

## Context

Can grep retry a failed close? Search for `File.close(move file)` in
[`searchFile`](0018-finish.md). The move rules out reusing the original
binding. Follow the return type to see whether the error gives the caller
another handle. If the function returns through `finish`, follow the cleanup
error into `FinishError.Cleanup` and `FinishError.Both`.

## Decision

A consuming cleanup operation takes ownership on every path. Its error
type tells the caller which operations remain available after failure.

| What the caller can do after failure | Example return type |
| --- | --- |
| Report the error. The caller has no handle left. | `Result<Unit, CloseError>` |
| Keep using the resource or try closing it again. | `Result<Unit, (Database, CloseError)>` |
| Retry cleanup through a dedicated handle. | `Result<Unit, (PendingClose, CloseError)>` |

Return the original resource only if it remains valid for normal use.
If only cleanup is safe, give the caller a type that exposes only that
operation. For example, a failed retry can return a new owner for the
next attempt.

```text
fn retry(pending: PendingClose)
    -> Result<Unit, (PendingClose, CloseError)> needs Fs
```

These are ordinary library types. A returned owner carries the same
[release or transfer obligation](0014-explicit-cleanup.md) inside a tuple,
an error or a `FinishError`. A function can return a pending close to
its caller. The type checker cannot guarantee a retry will eventually
succeed.

## Ordinary files

```text
fn close(file: File) -> Result<Unit, CloseError> needs Fs
```

`File.close` consumes the file even when it reports an error. The
[file cleanup research](../research/file-close.md) shows why. An operating
system can reuse a descriptor before reporting the failure. Retrying
could close another thread's file. The platform implementation handles
interrupted closes according to the target's rules.

Keep flushing, syncing and closing separate. Flushing sends buffered
bytes to the underlying writer. Syncing asks the system to persist writes.
Closing releases this handle. A successful close alone gives no durability
guarantee. For buffered file output, follow the writer and check that
the program flushes the buffer before it syncs the file. A search for
`File.close` alone misses both operations.

The [unused value rule](0010-discard.md) applies to cleanup. A bare
`File.close(move file)` statement fails to compile. A caller can inspect
the result, propagate it, combine it with the work result using
[`finish`](0018-finish.md), or explicitly discard it if it owns no resources.

## Checks for the prototype

1. Make a read fail. During close, give the old descriptor number to
   another file and report a close error. Expect `FinishError.Both` and
   verify that the second file stays open.
2. Reject use of the original binding after a failed database close.
   Accept a query through the database returned in the error.
3. Reject ordinary reads through a `PendingClose`. Accept a retry that
   moves it. If the retry fails, reject discarding the returned owner.
