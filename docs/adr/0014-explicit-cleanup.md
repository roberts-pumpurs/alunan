# 0014. Require explicit cleanup for every owned resource

Status: Accepted

## Context

Where does grep release its input buffer if a read fails? With implicit
destruction the reader has to reconstruct which values the function owns
at each exit. A search for the release operation can miss every error path.

## Decision

For the prototype, require every owned resource to be accounted for
exactly once on every normal exit path, including an early return through
[`?`](0009-recoverable-errors.md). Apply the same rule to owned strings,
vectors, buffers and files. Library authors do not opt in.

The owner must explicitly release the resource or transfer it to another
owner. A [move](0013-moves-and-copies.md) transfers the obligation. A borrow
leaves it with the owner. Ending a scope with an outstanding obligation
is a compile error. This replaces implicit scope cleanup in
[ADR 0012](0012-ownership.md).

The rule follows resources inside structs and results. Neither overwriting
the binding nor [discarding a value](0010-discard.md) can silently lose a
resource. A scalar count and a borrowed slice own no storage to release.

## Reading the error path

Search for `move buf` to locate the transfer or release. Check each earlier
`?` and `return` to see whether it can bypass that line. Assume allocation
and scanning both return the same error type in these examples.

```text
let mut buf = Buffer.new(alloc)?
let count = countMatches(&mut buf)?
Buffer.free(move buf, alloc)
Ok(count)
```

Reject this code. Failure in `Buffer.new` creates no buffer for the caller.
Failure in `countMatches` skips the release of a buffer the caller already owns.
The diagnostic should identify the acquisition, the early exit and the
release it bypasses.

For an infallible release, keep the scan result until the buffer is free.

```text
let mut buf = Buffer.new(alloc)?
let result = countMatches(&mut buf)
Buffer.free(move buf, alloc)
return move result
```

Here `countMatches` returns a count or error independent of `buf`. Both
paths reach `Buffer.free`. If the result still borrowed the buffer, the
[borrow checker](0012-ownership.md) would reject the release.

When several steps can fail, an [`attempt` block](0016-typed-blocks.md) can
collect the first error and let execution continue at the release.
For temporary storage, [`defer`](0052-defer.md) reserves the binding's
final move for release at the end of its declaring scope. The checker
rejects any competing move once execution reaches the declaration.
When success transfers the owner to the caller, use
[`errdefer`](0051-error-cleanup.md) to name an infallible release
for the failure paths. The scheduled move occurs only on those paths.

## Checks for the prototype

1. Reject a missing release for an owned string even when the code only
   reads it. Accept a borrowed string with no release.
2. Transfer a buffer into a struct. Reject an exit that abandons the
   struct and reject a second release through the original binding.
3. Inject a scan failure. The second example must release the buffer
   once and return the original error.

Accounting for an owner cannot guarantee that an operating system close
succeeds. Use [`finish`](0018-finish.md) to report a failed close alongside
the work result.

Check every [panic](0048-panic-recovery.md) and [typed raise](0049-typed-raise.md)
that can leave a scope. A handler can continue after that scope ends,
so it must never lose an owner along the way. Only [process abort](0047-abort.md)
explicitly permits skipping the release when the process ends.
Task cancellation remains open.

## Transferring a completed operation

In [result-transfer.alu](../../tests/programs/result-transfer.alu),
`forward` takes a `Result<String<A>, OutOfMemory>`. It can return
`move pending` without receiving an allocator handle. The type carries
the identity needed to check the later release. The call to `send`
supplies the handle. Its `mut outcome` parameter lets the helper change
the string in a cleanup error before releasing it.

The caller remains responsible for a moved argument until the call
starts. In `dispose(Ok(move b), checkedAdd(n, 1)?, alloc)`, overflow
would skip the call and leave the first argument with no owner.
Compute the checked sum before transferring the buffer.

Run `cargo test --locked result_transfer`. The tests cover this exit,
[a wrong allocator](../../tests/programs/result-transfer-wrong.alu),
reusing the moved result, stale views, failed allocation and cleanup.
The compiler requires the same error set on both sides of the call.
Bind a bare `Err` to an explicitly typed result before passing it
when no success value identifies the allocator.

## Owning struct fields

Search for `move state` in [owned-remainder.alu](../../tests/programs/owned-remainder.alu).
The first split transfers the buffer to `data`. The string still belongs
to `pending`. The compiler rejects [leaving a remainder behind](../../tests/programs/owned-field-leak.alu)
and names the field that still needs cleanup.

A struct can hold several buffers and strings that share one allocator
identity. The compiler infers it from the first initialized owner and
checks the others against it. Native code stores each buffer header in
the struct so a returned owner survives its creator's stack frame.
A [borrowed field](../../tests/programs/owned-views.alu) can outlive
the struct if the original storage lives long enough. A view of the
struct's own buffer cannot survive moving that buffer.

Run `cargo test --locked owned_remainder`. The interpreter requests four
bytes and then five. Failing either request leaves exactly one block to
release. Native tests check both allocation failures and both output
failures under address and undefined behavior sanitizers. The example
explicitly discards each output error and still attempts the next write.
See [nested storage](#nested-storage) and [two allocator parameters](0216-record-allocators.md)
for the rules when fields have different types or allocators.

## Transferring ownership through callbacks

Search for `close(move text` in [callback-owner.alu](../../tests/programs/callback-owner.alu).
The helper receives a string on success from `open(pool)?`. It transfers
the string to `step` and receives one back. The callback type preserves
the allocator identity across both calls. The compiler checks the body
of each callback against its own cleanup obligations.

The helper saves the write result, calls `close` and then propagates
the error. Using `?` on the write itself could bypass the release.
An open effect variable on a callback returning storage requires
`NoRaise`. Native callbacks return the string header by value.

Run `cargo test --locked callback_owner`. A failed allocation needs no
release. Both successful and failed writes require one release. The
tests also reject a second transfer, a stale view and an
[abandoned success](../../tests/programs/callback-owner-lost.alu).

## Nested storage

In [the envelope example](../../tests/programs/nested-owner.alu), search
for `move envelope` and follow `..rest` through the two splits. Extracting
the string leaves a `Chunk<A>` in the remainder. The caller transfers
that chunk to `write`, which frees the buffer. The caller frees the
string after the last write. The compiler rejects an
[abandoned remainder](../../tests/programs/nested-owner-leak.alu) at the
return and points to the split that created it.

Run `cargo test --locked nested_owner`. The interpreter requests four
bytes and then five. Failing either request leaves just the other block
to release. The native host checks both failures and each failed write.
The checker tests both field orders with two allocators. A nested owner
must use the same allocator as its siblings, even when the inner type
calls that parameter `B` and the outer type calls it `A`.
