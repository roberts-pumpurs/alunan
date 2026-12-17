# 0052. Reserve an owner's final move with defer

Status: Accepted

## Context

Can grep return its pending buffer after promising to free it? Can it
still grow the buffer? Compare [the pilot](../../examples/grep.alu)
with the example below.

```sh
rg -n 'defer|move pending|&mut pending|pending\.|Buffer.free|attempt' examples/grep.alu docs/adr/0052-defer.md
```

The release appears beside the acquisition. To see when it runs,
follow the braces. The loop's `break` leaves the buffer available
for the last line. An error at `Input.read(&mut chunk)?` exits the
function and runs the release.

## Decision

Allow `defer` in any lexical scope. When execution reaches the
declaration, reserve the binding's final [move](0013-moves-and-copies.md)
for an explicit, infallible release. Run it when control leaves the
innermost enclosing scope. Allow borrows and mutation until then.
Reject competing transfers at compile time. A move cannot cancel a
scheduled release.

Here is a short version of `search` with the loop in `scan`.

```text
fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>, Stall {
    let mut pending: Buffer<A> = Buffer.empty()
    defer Buffer.free(move pending, alloc)

    let found = scan(&mut pending, pattern, alloc)?
    Ok(found)
}
```

The declaration schedules a call. It takes neither the buffer nor
an exclusive borrow of the allocator at that point. On either return
path, evaluate the result, end temporary borrows, free the buffer and
then deliver the result. A returned view into the buffer would outlive
its storage. Reject that return under the [borrow rules](0012-ownership.md).

### What the programmer can still do

| After `defer Buffer.free(move pending, alloc)` | Why |
| --- | --- |
| Allow `report(pending.bytes(), pattern)?` | The view ends before the release. |
| Allow `appendGrowing(&mut pending, part, alloc)?` | The caller retains the buffer and can reborrow the allocator. |
| Allow `pending.clear()` | Clearing the contents preserves the owner. |
| Reject `send(move pending)` or `Ok(move pending)` | Either would take the owner needed for cleanup. |
| Reject another free, a second scheduled move or a split of the owner | Each competes with the scheduled move. |
| Reject `pending = Buffer.empty()` | Overwriting the binding would lose the first owner. |

A method that consumes its receiver counts as a move too. Reject a
move even if the programmer intends to move the value back. This lets
a reader trust the release without tracing every branch for a later
cancellation.

```text
error: cannot move pending into send
    defer Buffer.free(move pending, alloc)
                           ^^^^^^^ needed when search exits
    send(move pending)
              ^^^^^^^ ownership would leave search
help: borrow pending, or use errdefer if success transfers ownership
```

The release follows the binding. [Growing the buffer](0028-resource-effects.md)
can replace its backing allocation. A safe swap through exclusive
borrows can exchange two valid buffers. In both cases the release
consumes the value in `pending` at scope exit. Every displaced value
still needs an owner or a release. The replacement must satisfy the
binding's type, including its [allocator identity](0027-allocator-identity.md).

## Which scope owns the release?

Follow the braces of the innermost executable block. A function,
an `attempt`, a block expression, an `if` branch, a match arm with a
block and each iteration of a loop can all have their own releases.
Only declarations reached on the current path run.

```text
let mut chunk = [0u8; 8192]
let mut pending: Buffer<A> = Buffer.empty()
defer Buffer.free(move pending, alloc)

loop {
    let n = Input.read(&mut chunk)?
    if n == 0 {
        break
    }

    let mut scratch: Buffer<A> = Buffer.empty()
    defer Buffer.free(move scratch, alloc)
    scanChunk(&chunk[0..n], &mut pending, &mut scratch, alloc)?
}
Ok(())
```

In this separate scan, `pending` lives across reads. Each nonempty read gets
fresh scratch space. A normal iteration frees `scratch` before the
next read. A zero count breaks before the inner declaration, so that
iteration has nothing to free. The outer buffer remains available
after the loop. If `scanChunk` returns an error through `?` from the
function, free `scratch` first and `pending` second.

A `break` after the inner declaration runs that iteration's release.
An early return runs every reached release in the scopes it exits.
A propagated error that stops at an inner `attempt` leaves outer
releases pending. Exiting a branch consumes any owner scheduled for
release there, even if its binding was declared outside the branch.
Reject a later use unless the binding is valid on every incoming path.

## Which release runs?

Use [`errdefer`](0051-error-cleanup.md) when the caller should receive
the owner on success. Use `defer` when the body only needs temporary
storage. Both forms require the release's effects, including `Free<A>`.
Keep fallible cleanup such as `File.close` explicit with
[`finish`](0018-finish.md).

| Exit from the declaring scope | `defer` | `errdefer` |
| --- | --- | --- |
| Successful return or fallthrough | Run | Skip |
| Returned `Err` or propagated result error | Run | Run |
| Escaping raise or panic | Run | Run |
| Inner error handled while the declaring body continues | Wait | Wait |
| [Process abort](0047-abort.md) | Skip | Skip |

The placement rule for `errdefer` stays limited to functions and typed
`attempt` bodies. A suspended task retains its owners. A function that
runs forever may never reach its outer release, even while each loop
iteration releases its own resources. Task cancellation remains open.

Run releases from the innermost exited scope outwards. Within each
scope, run applicable releases in reverse declaration order across
both forms. For example, a builder can return the output while always
freeing scratch space.

```text
let output = makeBuffer(alloc)?
errdefer Buffer.free(move output, alloc)
let mut scratch = makeBuffer(alloc)?
defer Buffer.free(move scratch, alloc)
checkWithScratch(output.bytes(), &mut scratch)?
Ok(move output)
```

If scratch allocation fails, only the output release has been reached.
If the check returns an error, free scratch first and output second.
On success, free scratch and transfer output. The compiler can place
these calls on the [checked exit paths](0036-compiler-architecture.md)
without a runtime cancellation flag.

## Alternative considered

Automatically canceling the release on a move would allow a function
to give away the buffer on selected paths. A search for `Buffer.free`
would then find a release that a later edit could silently disable.
Prefer a compile error at the move. If only some branches transfer
ownership, use explicit releases on the other branches.

## Experiment

```sh
uv run --script docs/research/complexity/defer.py
```

The [experiment](../research/complexity/defer.py) parses the pilot.
It counts one release on successful and failed searches. Replacing
the EOF `break` with an early return, panic or raise still gives one
release on each exit. A direct abort skips cleanup. An inner error
followed by abort leaves the outer release unexecuted.

The block probes put an abort after the scope so a misplaced
function-level release would never run. They check a skipped branch,
a taken branch, a loop exit via `break` and repeated iterations.
The model counts zero, one or at least two releases.

The model rejects a second declaration, moves to a helper or into a
result, a manual free, an overwrite and a move inside an `if` branch.
It tracks one unshadowed name and explicit moves. It does not resolve
method receivers, verify borrows, check types or model two owners.
Test the scratch example, a returned view and a consuming method
when the compiler can check those properties.

## Consuming releases in Alunan

Search [the message example](../../tests/programs/deferred-owner.alu)
for `Message.release`. During construction, `errdefer` releases the
partly built message if either field fails to grow. Success transfers
both fields to the caller. In `send`, `defer` reserves the final move.
The caller can still grow the data field. The method receives its latest
allocation when the scope exits.

The compiler accepts a named function or a type-qualified method that
takes an owner and its allocator, returns `Unit` and requires only
`Free` permissions. For [a record with two allocators](0287-deferred-record-release.md),
use a helper such as `defer release(move parcel, left, right);`.
The compiler checks both allocator arguments together at the declaration.
It places the actual move and call on each applicable exit.
The body must release or transfer every owner. A [competing move](../../tests/programs/deferred-owner-moved.alu)
fails at the move and points back to the reservation.

Run `cargo test --locked deferred_owner`. The interpreter records four
requests of 4, 5, 4 and 8 bytes. Growth releases the original data.
Scope exit releases scratch, label and the updated data, in that order.
The tests fail each allocation and each write in turn. The native
harness checks the release count under the address and undefined
behavior sanitizers.

### Releasing the result of a build

In [the named release example](../../tests/programs/named-release.alu),
search for `releaseBuilt`. The caller lends the bytes to the writer
and leaves the final move to `defer`. The cleanup function matches
the result. It frees the buffer on success. On failure, `build`
has already run `errdefer releaseData`. The caller still releases
the title on either path.

A function taking [a mutable borrow](../../tests/programs/named-release-borrowed.alu)
cannot discharge the caller's obligation. The compiler checks the
entire parameter type, including the error type of a result, and
rejects [a different allocator](../../tests/programs/named-release-wrong.alu)
at the argument that conflicts.

Run `cargo test --locked named_release`. The interpreter and native
tests fail each of three requests and both writes in turn. On
successful growth the allocator releases request 2, the original
buffer. Scope exit releases request 3, its replacement, then
request 1, the title. Failed growth leaves request 2 for `errdefer`.

## Exchanging storage before release

Search [the swap example](../../tests/programs/storage-swap.alu)
for `Buffer.swap`, `String.swap` and `defer`. The two buffer fields
exchange their data pointers, lengths and capacities. The deferred
release frees the second field first. That field now holds `b"one"`.
The same operation on strings preserves the UTF-8 invariant. Neither
operation allocates, releases memory or copies the payload.

The compiler requires exclusive access to both operands. They must
have the same owner type and allocator identity. Two fields of one
struct share an identity even if a field permission omits its name.
Two independent parameters with unnamed allocators give no such
guarantee. Name the same allocator on both to allow the exchange.

Run `cargo test --locked storage_swap` for the release order, three
failed allocations and three failed writes. A [view saved before
the swap](../../tests/programs/storage-swap-stale.alu) cannot be read
afterwards. A view of an unrelated field stays valid.

## Releasing a Rust owner

In [preview](../../examples/rust-owner/src/main.alu), `defer state.release()`
reserves the final move and permits later borrows. Returning an error
through `?` runs the same release as a normal return. The generated
[Rust release](0132-rust-owners.md) has no ordinary failure result.
Its destructor can stall or abort. The checker requires both effects,
the crate's foreign effect and `Free<rust::system>` where the caller
registers the release.
