# 0027. Tie owners and allocation effects to allocator instances

Status: Accepted

## Context

Can grep promise to allocate only in its scratch arena while it
prints a diagnostic? Search for `needs Alloc<S>` below. Follow `S`
to the allocator argument, then check the handler installed for
`Diagnostics`. A handler that saves a copy can break that promise
even if every string goes back to the right allocator.

## Decision

Give each allocator scope a fresh identity. Use it in the owner type,
the explicit allocator argument and the allocation effect. Check the
identity through helpers, callbacks and handlers. Keep bare `Alloc`
for callers that allow requests through any allocator.

[ADR 0216](0216-record-allocators.md) tracks two allocator identities
through a struct constructor, a helper return and a split.

## Match each owner to one allocator

Suppose `saved` and `scratch` are two arenas of the same type.
Give each a fresh compile-time identity, called a *brand*. Use `P`
for the pattern arena and `S` for scratch. A generic parameter `A`
can stand for either identity. Each occurrence of `A` in one call
must stand for exactly the same identity.

```text
impl String<A> {
    fn concat(parts: &[&str], alloc: &mut Allocator<A>)
        -> Result<String<A>, OutOfMemory> needs Alloc<A>

    fn appendGrowing(&mut self, part: &str, alloc: &mut Allocator<A>)
        -> Result<Unit, OutOfMemory> needs Alloc<A>, Free<A>

    fn appendWithinCapacity(&mut self, part: &str) -> Result<Unit, Full>
    fn free(value: String<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A>
}
```

Start with a line allocated in scratch space.

```text
let line = String.concat(&["café"], scratch)?
String.free(move line, scratch)
```

The allocator argument fixes the type of `line` as `String<S>`.
Change the release to `String.free(move line, saved)`. Reject the
call because it requires `Allocator<S>` and receives `Allocator<P>`.
Even a function allowed to allocate in both arenas must pass the
matching allocator to `free` and `appendGrowing`. Freeing alone needs
no [allocation effect](0004-allocation.md). Borrowing the text still
gives an ordinary `&str`. Readers need no allocator parameter.

Apply the same rule to `Buffer<A>`. A conversion that reuses its
storage must preserve `A` on success and failure. To change arenas,
copy the text with `String.concat(&[line.asStr()], saved)` and account
for the original owner on both paths. For `String.empty()`, infer
one identity from later use or require an annotation like `String<S>`.
An empty string makes no request.

## What the effect adds

Keep allocator selection at the call site. Use the
[type parameter on the effect](0006-traits-and-effects.md) to limit
which requests can pass through that call. Here is the signature of
[`showDiagnostic`](0026-owned-strings.md) with `S` for scratch.

```text
fn showDiagnostic<S>(reason: &str, scratch: &mut Allocator<S>)
    -> Result<Unit, OutOfMemory | WriteError> needs Alloc<S>, Free<S>, Diagnostics
```

A test wants to capture the output. Suppose `CaptureGrowing` appends
to a caller's buffer and reports failure as a write error. The handler
takes the matching allocator for that buffer.

```text
fn testReport<P, S>(
    reason: &str,
    scratch: &mut Allocator<S>,
    log: &mut Buffer<P>,
    saved: &mut Allocator<P>
) -> Result<Unit, OutOfMemory | WriteError> needs Alloc<S>, Free<S> {
    handle showDiagnostic(reason, scratch) with CaptureGrowing(log, saved)
}
```

Reject this body. Both allocator arguments match their owners.
The [handler](0001-typed-effects.md) satisfies `Diagnostics` and adds
`Alloc<P>` and `Free<P>` because log growth can replace a block. The
function allows allocation and release only in `S`. It must work even
when `P` and `S` differ.

| Handler | Effects left at the call site |
| --- | --- |
| `CaptureWithinCapacity(log)` | `Alloc<S>, Free<S>` |
| `CaptureGrowing(log, saved)` | `Alloc<S>, Free<S>, Alloc<P>, Free<P>` |

To keep the promise, use the first handler and report a full buffer.
To allow the second, change the signature. A search for `Alloc<P>`
then finds the change in policy. A reader must still follow generic
[callback effects](0007-explicit-effects.md) and handler definitions
to identify the requests.

Keep bare `needs Alloc` as a broader promise that allows requests
through any available allocator. A caller promising only `Alloc<S>`
cannot call a helper declaring bare `Alloc`. Omitting all allocation
effects continues to guarantee zero requests. The explicit argument
selects the allocator. Installing a handler cannot redirect an existing
owner to a different arena or hide an allocation.

Start with fixed backing storage for the scratch arena. If it can
grow by requesting storage through `saved`, that request must also
contribute `Alloc<P>`. The allocator interface for exposing such
dependencies remains open.

## Where a fresh identity comes from

Use a block that exclusively borrows an existing arena. The spelling
is provisional. Here `pool` is an `&mut Arena` supplied by the caller.

```text
with allocator(pool) as scratch<S> {
    let line = String.concat(&["café"], scratch)?
    String.free(move line, scratch)
}
pool.reset()
```

Each entry introduces a fresh `S`. Two entries written with the same
name still have distinct identities. Only the scope can create its
allocator handle. The compiler must never equate identities just
because two borrows overlap. A generic helper receives the caller's
identity unchanged and can return a `String<S>` to that caller.

The exclusive borrow prevents resetting the arena through `pool`
during the block. The handle exposes no reset operation. Reject any
escape of the local identity, including through an error, a stored
callback or an outer binding. The ordinary borrow checker also prevents
a view into a local string from escaping. [Explicit cleanup](0014-explicit-cleanup.md)
still applies on every exit. The block supplies no implicit free and
does not redirect `?`.

Outside the block, the local name `S` is out of scope. If the body can
request storage through it, retain bare `Alloc` in the enclosing
contract. This costs precision. To promise a specific allocator to
callers, accept `Allocator<S>` from them and declare `Alloc<S>`.

## Cost and alternatives

The [Rust experiment and Koka example](../research/allocator-identity.md)
show how a fresh identity can connect values and effects. The
checker can erase the identity after type checking. The allocator
argument still carries the runtime state needed to perform the request.

Tracking only `String<A>` and `Allocator<A>` would catch the wrong free.
The original bare `Alloc` would accept both capture handlers. Adding
`Alloc<A>` makes that choice visible at the cost of more parameters
in signatures. A collection of `String<S>` also cannot directly hold
a `String<P>`. Try copying into a common allocator before introducing
a way to hide identities.

[ADR 0028](0028-resource-effects.md) applies the same rule to `Free<S>`.
The local block above contributes `Alloc` and `Free` to its caller.
The separate call to `pool.reset()` adds `Reset`.

## Checks for the prototype

1. Use two instances of the same arena implementation. Reject growth
   and release through the other instance. Name both bindings and
   the call that produced the owner.
2. Run the two capture handlers through a generic helper. Reject the
   growing handler under `Alloc<S>, Free<S>` even with spare capacity.
3. Reject an early reset, an escaping `Err(line)` and a callback that
   saves the scratch handle outside the block. Accept returning a new
   string created with a caller's allocator after freeing the local one.
4. Allocate and free inside a local scope. Reject a wrapper that omits
   `Alloc`. Repeat with only writes into existing capacity and accept it.

## Growing a field

In [the field writes example](../../tests/programs/field-writes.alu),
`state.label.appendGrowing("xxxxx", alloc)` uses the identity of
`state`. The struct declaration calls that identity `A`. A helper
that takes `state: State<S>` must pass an `Allocator<S>`, even if
its first type parameter names a different allocator. Run
`cargo test --locked field_writes` to check growth of both fields.

[The growth helper](../../tests/programs/field-growth.alu) takes
`row: State<S> only { &mut data }` and `scratch: &mut Allocator<S>`.
Follow `S` to `needs Alloc<S>, Free<S>`. The caller lends one field
and keeps responsibility for releasing it. Both engines use the
original field. Neither stores an allocator identity in the struct.

Removing `<S>` from the permission allows reads, clears and writes
within capacity. Growth and forwarding to a helper that requires
`State<S>` then fail. A function can also name the allocator on
`&State<S>` or `&mut State<S>`. The checker verifies the identity
even when the caller catches a panic. Run `cargo test --locked
field_growth` for [a mismatched call](../../tests/programs/field-growth-wrong.alu),
both argument orders, a renamed identity and failed requests.

## Fixed arenas in the compiler

Search for `Arena.fixed` in [the five-byte example](../../tests/programs/arena.alu).
The literal sets the storage limit in bytes. Zero is valid. Each arena
has the same 1 MiB limit as a fixed array. The native backend reserves
the bytes with the function's fixed arrays. The interpreter models the
same capacity with a counter and keeps the bytes in host vectors.
Neither path requests guest storage from a parent allocator.

Each successful request advances the cursor by the requested size.
A failed request leaves the cursor and the old owner untouched.
`free` consumes the owner. Only `pool.reset()` makes its bytes available
again. This choice keeps the allocator small and makes reuse visible
at the reset site. It can exhaust a pool during repeated growth even
when the final value would fit by itself.

The [scope checker](../../src/adr_0036_compiler_architecture/lower/arenas.rs)
reserves the pool for the entire block. It assigns a fresh identity
to each binding and checks for outstanding owners after deferred
releases. The compiler erases the identity and the final check.
[Copying out](../../tests/programs/arena-copy.alu) works because
`String.concat` takes the caller's allocator. Replacing `saved` with
`scratch` makes the result depend on the local identity.

Run `cargo test --locked arena_` for capacities 0 through 13, nested
scopes, captures, copied text, early exits and clean versus cached edits.

## Callbacks with explicit storage parameters

In [the direct writer](../../tests/programs/callback-storage.alu),
search for `write: fn`, `store: fn` and `grow`. The two occurrences of
`A` in the callback tie its buffer and allocator to the corresponding
parameters of `send`. The writer receives both by exclusive borrow.
The caller still owns the buffer. The effect parameter `E` carries
the writer's permissions through `send` and `relay`. The call that
supplies `grow` must allow allocation and release on that allocator.

The compiler numbers callback identities by first use. It looks up
the enclosing argument for each identity before checking the call.
This lets two helpers use different parameter names and declaration
orders without introducing a runtime identity. Passing [the wrong
allocator](../../tests/programs/callback-storage-wrong.alu) fails
even in an unused helper.

Run `cargo test --locked callback_storage`. The three-allocator test
varies declaration order, argument order, requested identity and
permitted identity across 324 combinations. The direct writer and
[the handler version](../../tests/programs/callback-allocator.alu)
request three bytes and then seven. Failure on the second request
leaves `one` available for output and cleanup.

## Callbacks with a retry handle

Search [the callback example](../../tests/programs/finish-recovery-callback.alu)
for `verify: fn`. Its only use of allocator `A` is in the retry handle
inside `FinishError`. The callback can change the success type from
a count to a flag. The ticket still belongs to `A`.

The first callback check only looked at the success type and a direct
error pair. It missed the ticket inside the combined error and rejected
a valid declaration. Both checks now use the same
[lookup](../../src/adr_0019_cleanup_ownership.rs).
Run `cargo test --locked finish_recovery_callback` for direct close,
retry, allocation failure and a [different allocator](../../tests/programs/finish-recovery-callback-wrong.alu).

## Inline successes

In [inline-recovery.alu](../../tests/programs/inline-recovery.alu),
`consume(move buf, Ok(9), alloc)` gives the callee two allocator
parameters. Only the last argument identifies the allocator for
the ticket. The success value `9` carries no storage.

The first implementation used the callee's second parameter as an
index in the caller's one-element table. It crashed during checking.
The compiler now evaluates the scalar in argument order, then uses
the matching argument or the [callback declaration](../../tests/programs/inline-recovery-callback.alu)
to resolve the ticket type. If [no argument supplies the identity](../../tests/programs/inline-recovery-unknown.alu),
bind the result with an explicit type before the call.
Run `cargo test --locked inline_recovery`.

## Inline errors

Which allocator does `Err(OutOfMemory)` use when the parameter
type is `Result<Buffer<Y>, OutOfMemory>`? The error carries no
buffer. In [the callback](../../tests/programs/inline-failure-callback.alu),
follow `Y` to the second allocator passed to `relay`. The first
allocator belongs to a local arena.

In [the direct call](../../tests/programs/inline-failure.alu), the
last argument supplies the allocator for a pair of owners. The
compiler can wait for that identity to finish checking the result.
It must still evaluate `mark(b"reason", 9)` before `mark(b"next", 9)`.
If [the call supplies no identity](../../tests/programs/inline-failure-unknown.alu),
declare the result type on a local binding. Run
`cargo test --locked inline_failure`.

## Inline cleanup failures

In [inline-finish.alu](../../tests/programs/inline-finish.alu), search
for `consume(Err`. Each call constructs a different error.

- `Cleanup` brings a buffer and a ticket. The first owner fixes the
  allocator. A [ticket from a different allocator](../../tests/programs/inline-finish-wrong.alu)
  fails at the second field.
- `Both` brings a work error and a ticket. The ticket fixes the
  allocator, whether passed with its reason or inside a bound pair.
- `Work` brings no owner. The final argument supplies the allocator.
  The work error still evaluates before `mark(b"next")`.

[An ordinary error in the same union](../../tests/programs/inline-finish-union.alu)
also carries no owner. The compiler checks the actual constructor
before deciding which arguments supply an identity. Run
`cargo test --locked inline_finish` for both execution paths,
failed writes and allocation failures.
