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

## Consuming methods

Search [the descriptor simulation](../../tests/programs/failed-close.alu)
for `File.close(move file, alloc)`. Its first parameter owns the file.
The compiler treats the call as a transfer even on the failure path.
There is no implicit move in `file.close(alloc)`. Calling
`file.read()` borrows the file through `&self`.

The program defines `File<A>` as a descriptor number and an owned
scratch buffer. The buffer carries the cleanup obligation. A handler
models the descriptor table. On close failure, it replaces file
`a` with file `b` in the same slot before returning the error.
The program verifies that the replacement survives and counts one
close in each of the four read and close outcomes. The compiler
rejects [retrying the consumed file](../../tests/programs/failed-close-retry.alu)
at the second move.

Run `cargo test --locked failed_close`. The interpreter and native
tests also fail each scratch allocation in turn. Both verify one
release per successful request. This models descriptor reuse in
Alunan. It does not open a host file or make a scalar descriptor
an opaque resource.

## Fallible acquisition

In [the acquisition program](../../tests/programs/acquire.alu),
`acquire` returns `Result<File<A>, OutOfMemory>`. The success value
owns a scratch buffer. Its allocator identity survives forwarding,
`?` and `match move`. The interpreter moves the record into the result.
Native code stores the record inside the result so its buffer header
survives the call. On error, `errdefer` frees the scratch buffer and
the caller receives no file.

The caller can inspect the file through `match &next` and update it
through `match &mut next`. A view of the scratch bytes keeps the result
borrowed until the last use of the view. Moving the result transfers
the obligation to the success binding. The compiler rejects
[abandoning that binding](../../tests/programs/acquire-abandoned.alu).

Run `cargo test --locked acquisition`. The tests inject each allocation
failure and a failed write. They also move the write error exit ahead
of close and compare clean and cached diagnostics. This implementation
covers structs that own storage and contain no borrowed views.

## Returning an owner on failure

In [pending-close.alu](../../tests/programs/pending-close.alu), search
for `Database.tryClose(move db`. When the database is busy, the caller
gets a new binding in `Err((returned, _))`. It can query the size through
`returned`. The old `db` stays moved. The second method, `Database.close`,
returns a `PendingClose` on failure. Only that type's methods are available.
The program borrows the handle, clears its buffer, retries twice and
releases the buffer even if the last retry fails.

The compiler accepts `Result<T, (Owner<A>, E)>` when `T` is a scalar,
a buffer or a string and the owner holds storage without borrowed views. Here `E` is a built-in error or
an enum without payloads. A consuming match must bind the owner.
[Ignoring it](../../tests/programs/pending-close-lost.alu) fails at
the pattern. A borrowed match leaves the owner in the result. The
`?` in `forward` requires the destination to preserve the owner's
type and allocator identity. Neither engine allocates a second buffer.

A borrowed error field needs its own projection in the compiler graph.
The arithmetic checker represents a known failure as minus one. Reading
the handle as a success payload would tell the solver that minus one
fits in a `usize`. That contradiction hid an [unsafe index](../../tests/programs/pending-close-index.alu).
Run `cargo test --locked pending_close` for the index and its guarded
version, both close outcomes, allocation failure and repeated retries.

## Returning a count on success

In [recovery-value.alu](../../tests/programs/recovery-value.alu),
`closeAndCount` returns the number of bytes closed. Search for
`match &outcome` to see where `confirm` reads that count. The later
`(move outcome)?` returns the same ticket and reason on failure.
On success, `confirm` returns a `Bool`. The two functions use the
same result layout. The count and flag fit in the word that holds
the error code on failure.

Run `cargo test --locked recovery_value`. The tests cover the
[wrong success type](../../tests/programs/recovery-value-wrong.alu),
a missing boolean arm, a changed owner and allocation failure.

## Transferring both error fields

[The forwarding example](../../tests/programs/recovery-pair.alu)
binds both fields with `Err(failure)` and returns them with
`Err(move failure)`. Search for `let (ticket, cause) = move failure`
to find where the caller takes responsibility for the ticket.
The whole pair and the ticket each move once.
[Ignoring the ticket](../../tests/programs/recovery-pair-lost.alu)
fails at the split. Run `cargo test --locked recovery_pair`.

## Private fields on retry handles

Search [database.alu](../../tests/programs/support/database.alu) for
`pub number`. A caller can read the ticket number. Only code in that
file can name the buffer field. [The caller](../../tests/programs/private-field.alu)
moves the ticket into `PendingClose.retry`, which frees the original
four bytes. [Reading the buffer](../../tests/programs/private-field-read.alu)
fails even in a method that the caller adds to the handle.

A split can carry a private field in
[`..rest`](../../tests/programs/private-field-rest.alu). The defining
file's methods can still use that field. Returning a view through a
[public operation](../../tests/programs/private-field-view.alu) keeps
the source borrowed through the last use of the view.

Run `cargo test --locked private_field` for both close outcomes, a
failed allocation, a split passed through `finish` and attempted
access through aliases. The compiler checks visibility before execution.

[Passing the pair through `finish`](0018-finish.md#returning-a-retry-handle)
preserves the ticket on both cleanup failure paths.

## Passing the retry handle directly

In [the inline retry example](../../tests/programs/inline-retry.alu),
search for `count(Err` and `relay(Err`. The first call moves the
ticket and reason into the error. The second moves the entire pair.
Neither call takes an allocator. Both infer the allocator identity
from the ticket. A later [conflicting argument](../../tests/programs/inline-retry-wrong.alu)
fails at the call and points back to the ticket.

Run `cargo test --locked inline_retry`. The interpreter and native
tests check one four-byte allocation and one release after either
a successful close or a retry. A failed allocation reaches neither.

## Returning storage or the original owner

In [recovery-storage.alu](../../tests/programs/recovery-storage.alu),
search for `Store.detach`. Success returns the buffer inside the
store. Failure returns the store itself, so the caller can still
query its size. Both paths move the original binding.

The caller borrows the result to read its size. The question mark
in `inspect` transfers a failed store into a result whose success
type is now `Bool`. On success, the caller frees the detached buffer.
On failure, it takes the buffer out of the returned store and frees it.

The compiler rejects [discarding the buffer](../../tests/programs/recovery-storage-lost.alu)
and currently requires [one allocator identity](../../tests/programs/recovery-storage-brand.alu)
for both alternatives. Run `cargo test --locked recovery_storage` for
a buffer, a string, a refused allocation and a borrowed release.
The [layout probe](../research/error-layout.md#alternative-owners)
checks that the success value needs no extra storage.
