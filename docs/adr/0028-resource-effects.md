# 0028. Track storage release and arena reset as separate effects

Status: Accepted

## Context

Can [grep](../../examples/grep.alu) release storage before it finishes
reading standard input? Search for `Buffer.free`. The one call runs
when `search` exits. Search for `appendGrowing` too. Either call can
replace the buffer and release its old storage. Read the allocator
implementation to see when it can grow a block in place.

## Decision

Add `Free<A>` and `Reset`. Like [`Alloc<A>`](0027-allocator-identity.md),
each describes what a call can do on any path. The compiler checks
helpers, callbacks and installed handlers. Handling `Output` locally
cannot hide a release or reset performed by the handler.

- `Free<A>` permits returning an individual storage block to allocator
  `A`, including surrendering the old block during replacement. The
  allocator may keep the memory for reuse. Bare `Free` covers any
  allocator. Use it when a release happens inside a local scope
  whose identity the enclosing signature cannot name.
- `Reset` permits resetting an arena for reuse. It applies to the arena
  itself after its allocator scope ends. Start with one effect covering
  all arenas.

Neither effect supplies a resource or installs a cleanup handler. The
caller still passes the allocator or arena explicitly. The compiler
checks [ownership](0014-explicit-cleanup.md) independently. Declaring
`Free<A>` cannot justify a double free, a missing release or a release
through the wrong allocator.

| Operation | Possible memory effects |
| --- | --- |
| Transfer a buffer to another owner | None for the move itself |
| Clear the byte buffer and keep its capacity | None |
| Append within capacity or report `Full` | None |
| Construct a string with one request and no temporary allocation | `Alloc<A>` |
| Grow a buffer that may replace its old block | `Alloc<A>, Free<A>` |
| Release the final block | `Free<A>` |
| Reset an arena that retains its backing storage | `Reset` |

An arena reset that returns backing blocks to a parent allocator `P`
also needs `Free<P>`. A reset never discharges outstanding obligations
to release individual owners.

For example, the [diagnostic writer](0026-owned-strings.md) can
release a message even when its caller forbids new allocations.

```text
fn writeDiagnostic<A>(message: String<A>, alloc: &mut Allocator<A>)
    -> Result<Unit, WriteError> needs Diagnostics, Free<A> {
    let written = Diagnostics.line(bytes(message.asStr()))
    String.free(move message, alloc)
    return move written
}
```

Changing the body to build a new prefix with `String.concat` would
require `Alloc<A>` as well. A single `Memory<A>` effect would accept
that change without a signature edit.

## How many releases can one owner cause?

Use the [eight-byte reads](../grep.md#the-case-that-forces-a-memory-decision)
and an empty buffer. Request eight bytes on the first append and
double capacity on demand. The three appends bring the line length
to 8, 16 and 17 bytes.
I simulated two growth strategies with capacities 8, 16 and 32.

| Case | Allocation or growth requests | Releases during growth | Releases at cleanup |
| --- | ---: | ---: | ---: |
| Grow in place | 3 | 0 | 1 |
| Replace the block on each growth | 3 | 2 | 1 |
| Reject the second request and keep the first block | 2 | 0 | 1 |
| Read `ark\n` in one chunk and borrow it directly | 0 | 0 | 0 |

These are model results. The pilot has no fixed growth policy yet.
All four paths consume `pending` exactly once. Even an empty buffer
must reach `Buffer.free`, though it has no storage to return.

Both `search` and its caller declare `Free<A>`. Removing the final release
breaks the ownership rule.
Removing only `Free<A>` breaks the effect rule even if the caller
takes ownership of the final buffer. Growth alone can release a block.

```text
fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>, Stall
```

A narrower operation could promise to grow in place or fail. Its
signature would need only `Alloc<A>` if it never surrenders a block.
The cost of distinguishing the two operations is a longer signature
for every helper that can replace storage.

## Why does reset have no allocator parameter?

Consider a caller that wants to reuse an arena after each search.
Assume the arena retains its backing storage.

```text
fn searchOnce(pattern: SearchPattern, pool: &mut Arena)
    -> Result<Bool, SearchError> needs Input, Output, Alloc, Free, Reset, Stall {
    let result = with allocator(pool) as scratch<S> {
        search(pattern, scratch)
    }
    pool.reset()
    return move result
}
```

Saving the result lets a read or write failure reach the reset.
The scope borrows `pool` exclusively. Calling `pool.reset()` inside it
is illegal even with `Reset` in the signature. After the block, `S`
has gone out of scope. The next use of the same pool gets a fresh
identity. A signature using `Reset<S>` would refer to the expired
identity.

A reader can search for `Reset` to find every function that declares
it directly. To learn which arena a function with two pools resets,
follow the receiver of `.reset()`. An effect like `Reset<P>` would
need a separate identity `P` that lasts as long as the pool. Defer
that extra parameter until a caller needs to distinguish two pools.

## Other resources

Add a distinction when a caller has a reason to allow one operation
and forbid another through the whole call chain. For example, a file
scanner might be allowed to read an existing handle while opening
another path is forbidden.

```text
fn countFileMatches(file: &File) -> Result<Int, ReadError> needs ReadFile
fn close(file: File) -> Result<Unit, CloseError> needs CloseFile
```

The borrowed parameter already prevents closing that particular file.
A `ReadFile`-only contract would also rule out opening or closing
another file through the host. A local handler can satisfy a service
request. Its own host operations remain visible to the caller.
The [close result](0019-cleanup-ownership.md) still describes failure
and the [move](0013-moves-and-copies.md) still consumes the file.

The same test applies to flushing and syncing. A caller might allow
writing buffered bytes but forbid a request for durable storage.
Separate `FlushFile` and `SyncFile` effects would let the checker
reject a helper that adds a sync. A generic `Free` for every kind
of resource would lose that distinction.

[ADR 0029](0029-scoped-io.md) adopts scoped filesystem effects,
path restrictions and aliases. The examples here omit the scope.
Ordinary moves, borrows and writes into existing capacity already
have rules a reader can trace in source.

## Checks for the prototype

1. Allow a helper that only releases a buffer under `Free<A>` without
   `Alloc<A>`. Reject the same helper with only `Alloc<A>`.
2. Run the four cases above through a counting allocator. Check both
   the number of blocks returned and the single consumption of the owner.
3. Install an output handler that releases a saved buffer in `P`.
   Reject the installation under `Free<S>` for distinct identities.
   Repeat through a generic callback.
4. Force a read failure. Check that `searchOnce` resets the pool once
   and returns the original error. Move the reset into the active scope
   and expect a borrow error. Remove `Reset` instead and expect a
   missing effect at `pool.reset()`.

## Reset after an error

In [readOnce](../../tests/programs/arena-read.alu), the `attempt` catches
the failed read. The allocator block alone would let `?` return from
the function before reset. Search for `pool.reset()` and follow
`move result` to see which error survives. The native test injects a
read failure and counts two three-byte requests, two releases and one
reset. The second request needs the entire pool.

[The callback example](../../tests/programs/arena-handler.alu) charges
both replacements to the local pool. Removing `Reset` from `main`
rejects installation of the handler that calls `pool.reset()`.
Run `cargo test --locked arena_` for both examples.
