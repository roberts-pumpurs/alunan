# 0047. Make process termination visible with Abort

Status: Proposed

## Context

Can a reader end grep before it releases the pending line? Search the
[pilot](../../examples/grep.alu) for the read, its error path and the
release.

```sh
rg -n 'Abort|abort\(|Input.read|attempt|Buffer.free|ReadError|fn fail' examples/grep.alu
```

Follow `ReadError` through `?` to the end of `attempt`. The search frees
`pending` before `main` reports the error and returns 2. There is no
`Abort` in the pilot. The pilot leaves the choice of reader to the host.
To check a complete program, follow the `Input` handler too. Its own
effects apply where the program installs it.

The [Rust experiment](../research/panics.md) shows why catching a panic
outside the search would change this answer. Unwinding skips the explicit
release. Alunan has no implicit destructor to take its place.

## Proposal

Keep the pilot on [`Result`](0009-recoverable-errors.md). A broken pipe,
a failed read and an allocator refusing a request all have error paths.
An [unproved byte access](0041-indexing-and-arithmetic.md) remains a
compile error. None of these cases introduces a panic.

A different failure can make cleanup itself suspect. Suppose an
allocator detects a corrupt free list. Calling `Buffer.free` again
would ask that same allocator to update the list. Give the program
one built-in function to stop the entire process. An allocator that
uses it must expose that choice to callers through `Abort`.

```text
fn abort() -> Never needs Abort
```

`Never` says the caller cannot execute the next statement. `Abort` says
the program may terminate the entire process. Any diagnostic is an
ordinary call with its own effects. For example, an application could
write this helper.

```text
fn fatal(message: Bytes) -> Never needs Diagnostics, Abort {
    discard Diagnostics.line(message)
    abort()
}
```

If the write fails, the helper still calls `abort()`. If the write
blocks, the process can wait there. Call `abort()` directly when the
program cannot rely on its writer.

- End the process without unwinding, calling user hooks or promising
  to flush output. Previously written bytes can remain visible.
  Neither `attempt` nor a handler can catch the abort. A task that
  needs to stop while its siblings continue needs a separate design.
- Check `Abort` like [other declared effects](0007-explicit-effects.md)
  through private helpers, callbacks and installed handlers. Reject
  attempts to handle the marker itself. A search for `Abort` misses
  generic `needs E` declarations. Follow the callback to resolve `E`.
- Check the effect before optimization. Generate no runtime permission
  test. In the interpreter, end the guest program and report the
  outcome to the host. Keep the compiler process alive.
- Omitting `Abort` rules out a language-level request to kill the
  process. It gives no protection against an external kill, a machine
  fault or a host implementation that violates its contract.

## How this changes the return guarantee

```text
fn checkState(broken: Bool) -> Unit needs Abort {
    if broken {
        abort()
    }
}
```

This function either returns or ends the process. It has no loop and
needs no [`Stall`](0045-termination.md). If we accept this proposal,
the return guarantee in ADR 0045 must also require absence of `Abort`.
A returning function that can also run forever needs `Stall` as well.

[An event loop](0046-never.md) and `abort()` both return `Never`.
Only the latter necessarily ends the process. A `Never` helper that
declares `Abort` could still choose the event loop on some inputs.
The checker cannot infer certain process termination from that
declaration. Keep the existing termination check for those calls.

## May an abort skip a live owner?

### Allow immediate abort

I recommend allowing an abort while the caller owns a resource.
Keep [explicit cleanup](0014-explicit-cleanup.md) on every path that
returns, including every `Err`. If a helper calls `abort()` while
`search` owns `pending`, the release never runs. A file can likewise
miss its final write or close. A reviewer must check for `Abort` on
calls between acquisition and release.

### Require cleanup first

Reject a call that may abort while the caller still owns a resource.
Apply this at every call, including calls through an effect handler.
A reader that might abort would be unusable while
grep owns `pending`, even if that reader never touches the buffer.
It could return an error instead. The caller could then release the
buffer and decide whether to abort. This preserves a stronger cleanup
rule. In the corrupt allocator example it could force the caller to
use the damaged allocator before it can stop the process.

### Leave the operation out

We can also omit `abort()` entirely for the pilot. No current example
requires it. If we later want a catchable panic like the
[handler alternative in ADR 0009](0009-recoverable-errors.md#alternatives),
we need a rule for every owner between the failure and the catch,
including resources whose close can fail.

## Checks for the prototype

1. Read `b"ba"` and fail the second read. Expect one release, a
   diagnostic attempt and exit code 2. Require no `Abort`.
2. Call `checkState` from a private helper that omits `Abort`. Reject
   the call. Repeat through a generic callback and a reader that
   aborts. Identify the missing effect at the handler installation.
3. Under the proposed rule, have that reader abort on the second read.
   Expect zero releases and no return to `main`. Test native code in
   a child process. Under the stricter alternative, reject the program
   before execution and point to the owner and the call.
4. Reject `Abort` in a [function used in a type](0044-pure-functions.md).
   Reject a handler that tries to turn `abort()` into an `Err`.
