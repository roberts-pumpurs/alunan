# 0004. Make allocation visible to callers

Status: Accepted

## Problem

The [grep pilot](../grep.md) can compare a pattern with a line it already
has. Reading an entire line of unknown length can require more storage.
A programmer should be able to tell which call can request memory without
reading every helper.

## Decision

[Callers pass allocators explicitly](0000-first-compiler.md), as in
[Zig's allocator convention](https://ziglang.org/documentation/master/#Memory).
A caller can use one allocator for a pattern that lives for the whole run
and another for scratch space that it resets after each line.

The compiler checks the `Alloc` effect through every call. If the effects
of a call exclude `Alloc`, the call makes zero dynamic allocation requests
on every path. If they include `Alloc`, the call may request memory.
A buffer with spare capacity can still skip the request.

For a [generic callback](0001-typed-effects.md), the compiler includes the
callback's effects before checking this guarantee. Passing a callback that
grows a list makes the call potentially allocating.

For example, consider these possible library signatures.

```text
fn matches(line: Bytes, pattern: Bytes) -> Bool

fn appendWithinCapacity<A>(buf: &mut Buffer<A>, bytes: Bytes) -> Result<Unit, Full>

fn appendGrowing<A>(buf: &mut Buffer<A>, bytes: Bytes, alloc: &mut Allocator<A>)
    -> Result<Unit, OutOfMemory> needs Alloc<A>, Free<A>
```

Both operations [borrow the buffer exclusively](0012-ownership.md).
The caller keeps ownership of the buffer. [`Alloc<A>`](0027-allocator-identity.md)
identifies the allocator. [`Free<A>`](0028-resource-effects.md) covers
returning the old block when growth moves the bytes.

## What counts as an allocation?

Count requests for fresh storage or growth through any allocator, including
an arena backed by memory the caller already owns. A failed request counts.
A fixed stack local, a view over a line and a write into existing capacity
make no such request. This promise does not bound stack usage or count
memory used inside the operating system.

An allocator argument alone cannot enforce the promise. A helper could
use an allocator stored in a collection. A local handler could hide a
request in the same way. Supplying a writer discharges the caller's need
for [`Output`](0001-typed-effects.md), but supplying an allocator must
preserve the fact that the function may allocate.

A compiler that silently puts a captured variable on the heap would break
the same promise. A native implementation must either find a representation
that needs no allocation or report the requirement. A host implementation
of an operation must honor its declared contract.

## Tests that distinguish the designs

1. Insert an allocating helper in `matches`. Reject it and show the call
   path even if a test never reaches that branch.
2. Append eight bytes to an empty buffer of capacity eight. A ninth byte
   with `appendWithinCapacity` must return `Full` and leave the bytes intact.
   A counting allocator must see zero requests.
3. Repeat with `appendGrowing` and an allocator that rejects the first
   growth request. Check that the caller gets `OutOfMemory` and that the
   first eight bytes remain valid.
4. Replace a writer that uses a fixed buffer with one that grows a list.
   Reject the substitution wherever the caller promised no allocation.

## Runnable prototype

When can a three-byte line cause an allocation? Start in
[streaming grep](../../examples/stream.alu).

```sh
rg -n 'Allocator<|Alloc<|Free<|Buffer\.|appendGrowing|pending\.|report\(' examples/stream.alu
```

If a read contains all of `ark` and its newline, `report` borrows the
three bytes from `chunk`. If the read ends after `ar`, the first
`appendGrowing` that runs must save those two bytes before the next
read. Even `ark` without a newline needs storage because the next
read could supply more of the line. The source shows both calls that
can grow the buffer. Predicting the request count also requires the
read boundaries and the capacity left by earlier lines.

```alunan
let mut pending: Buffer<A> = Buffer.empty();
defer Buffer.free(move pending, alloc);
```

The command supplies one system allocator to `main<A>`. The function
passes it to `search`. The [identity checker](../../src/adr_0027_allocator_identity.rs)
substitutes the caller's identities in helper and handler signatures.
The interpreter passes the allocator handle. It stores no identity
tag on the buffer.

[Buffer.empty](../../src/adr_0004_allocation.rs) makes no request.
`appendWithinCapacity` returns `Err(Full)` before changing the bytes
if they will not fit. On growth, `appendGrowing` requests the larger
of the required length and twice the old capacity. It copies the
prefix and releases the old block only after the new request succeeds.
`OutOfMemory` leaves the caller with the original buffer.
`clear()` keeps the block for the next line.

The compiler puts [scheduled releases](0052-defer.md) on scope exits,
including the error edge of `?`. The [ownership check](../../src/adr_0014_explicit_cleanup.rs)
requires the same live owners at control-flow joins and no outstanding
local owners at a return. A release consumes even an empty owner. Only
a buffer with storage returns a block to the allocator.

The [tests](../../src/adr_0004_allocation/tests.rs) pass two allocators
to the interpreter, count requests and inspect the blocks returned
after read, write and allocation failures. Rust still provides interpreter
frames and fixed arrays. The prototype supports local buffer owners,
borrowed arguments and handler captures. Returning an owner, retaining
a view beyond a call and creating local allocator scopes remain open.
