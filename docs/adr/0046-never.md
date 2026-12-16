# 0046. Express the absence of a normal return with Never

Status: Accepted

## Context

Can the caller run cleanup after starting an event loop? Search the
example below for `-> Never` and `pump(`. Follow each call to see
which paths can reach the next statement.

```sh
rg -n -- '-> Never|pump\(|Stall' docs/adr/0046-never.md
```

Compare with [grep](../../examples/grep.alu), where `n == 0` and `?` let the
search finish and reach `Buffer.free`.

## Decision

Use `Never` as a built-in type with no values. It fits the existing
return type syntax. An intentional endless loop can use this contract
without declaring `Stall` or annotating the loop.

```text
effect Events {
    fn processNext() -> Unit
}

fn pump() -> Never needs Events {
    loop {
        Events.processNext()
    }
}

fn run(background: Bool) -> Unit needs Events, Stall {
    if background {
        pump()
    }
}
```

The compiler must establish that no path in `pump` returns to the
caller. A reachable `break` that lets the body finish would violate
that promise. So would propagating an error out of `pump` with `?`.
A service that can return a shutdown error can instead declare
`Result<Unit, ShutdownError>` and `Stall`.

When `background` is false, `run` finishes. When true, it transfers
control to `pump`. The caller of `run` needs to see both possibilities.
Require `Stall` on this mixed path. A wrapper that always calls
`pump` can itself return `Never`. Searching for `Stall` alone
would miss such wrappers, so search for both declarations.

Keep checking the work inside the event loop. An inner scan stuck
on one byte still triggers the [compile error for a loop that makes
no progress](0045-termination.md).
A `Never` call produces no value to discard or use in a
[refinement](0044-pure-functions.md). Keep [cleanup obligations](0014-explicit-cleanup.md)
on every returning path. A release written after `pump()` is
unreachable.

Release or transfer every live owner before a permanent handoff.
Check this at a call returning `Never`, after its consuming arguments
have moved, and at entry to an endless event loop. A loop with a
reachable `break` can still reach cleanup. Check ownership on each
path. A scheduled `defer` cannot run after a permanent handoff.

```text
Buffer.free(move pending, alloc)
pump()
```

A caller can also write `stop(move pending, alloc)`. Now the callee
owns the buffer and must account for it. Search for `move pending`
in [both paths](../../tests/programs/handoff.alu). A caller that
[only schedules a release](../../tests/programs/handoff-leak.alu)
would strand the buffer on the background path.

[`abort()`](0047-abort.md), [`panic(move info)`](0048-panic-recovery.md)
and [`Raise.raise(move error)`](0049-typed-raise.md) also return `Never`.
Only `abort()` ends the entire process immediately. A handler can
finish after a panic or raise, but execution never resumes at the
operation that raised it. Check owners on the path to the handler.

## Checks for the prototype

1. Accept `pump` as written. Reject a reachable normal return or
   a fallthrough path. A failed termination proof alone cannot
   establish that a function never returns.
2. Remove `Stall` from `run` and reject the call to `pump`.
   In a separate edit, change only the result of `run` to `Never`
   and reject the false path.
3. Reject a conditional scan that repeats the same state inside
   `pump`. Keep the outer event loop free of annotations.
4. Run `cargo test --locked handoff`. Reject a remaining owner even
   when a different owner moves into the call. Check one release on
   each successful allocation and none after allocation failure. Run
   `cargo test --locked abort` for direct process exit with a live owner.

## Checking a break before cleanup

In the [dead break example](../../tests/programs/handoff-dead-break.alu),
`flag && !flag` rules out the only exit. Looking for a jump to the
continuation used to let this program pass. Now the cleanup checker
records the owner at the loop head. The [constraint checker](../../src/adr_0061_constraint_checking.rs)
asks whether the continuation is reachable in the same graph it uses
for arithmetic. It checks all breaks and back edges. An unreachable
loop head creates no obligation. An inconclusive query cannot justify
keeping the owner.

Run `cargo test --locked handoff`. A break after two increments works,
as does adding a second break guarded by `state.n == 42`. The analysis
allows any input consistent with the signature and any result consistent
with an opaque call's contract. It cannot establish that a service will
eventually choose an exit. The compiler repeats this reachability query
even if it has cached arithmetic proofs for the function.

## Files at a handoff

Search [handoff-file.alu](../../tests/programs/handoff-file.alu) for
`move file`. One path gives the file to `stop`, another closes it locally.
Both consume it once, even if the host reports a close error. The middle
path calls `abort()` directly with the file still open. The host sees
no close request on that path.

Run `cargo test --locked handoff`. Both engines use the same seven
[host cases](../../tests/support/handoff.rs). The checker points to
the file owner when a call to `pump` or an [impossible break](../../tests/programs/handoff-file-dead.alu)
would strand it. Replacing `flag && !flag` with `flag` permits cleanup
after the loop.
