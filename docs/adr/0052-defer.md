# 0052. Reserve an owner's final move with defer

Status: Proposed

## Context

Can grep return its pending buffer after promising to free it? Can it
still grow the buffer? Compare [the pilot](../../examples/grep.alu)
with the example below.

```sh
rg -n 'defer|move pending|&mut pending|pending\.|Buffer.free|attempt' examples/grep.alu docs/adr/0052-defer.md
```

Today a reader follows each `?` to the end of `attempt`, then finds
the release. With `defer`, the release appears beside the acquisition.
The reader still has to find the end of the enclosing body and any
earlier exits to know when it runs.

## Proposal

Allow an explicit, infallible release on every exit from a function
or typed `attempt` body. Once execution reaches the declaration, reserve
the owner's final [move](0013-moves-and-copies.md) for that release.
Keep the owner available for borrowing. Reject other attempts to
transfer ownership.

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

The guarantee concerns ownership of the buffer. [Growing it](0028-resource-effects.md)
can replace its backing allocation. The release sees the buffer's
current contents. A helper that swaps two whole owners through
`&mut` poses a separate question. A caller's move check alone cannot
guarantee that the original resource stays in the same binding.
Decide whether to allow such swaps before promising resource identity
across a mutable call.

## Which release runs?

Use [`errdefer`](0051-error-cleanup.md) when the caller should receive
the owner on success. Use `defer` when the body only needs temporary
storage. Both forms require the release's effects, including `Free<A>`.
Keep fallible cleanup such as `File.close` explicit with
[`finish`](0018-finish.md).

| Exit from the declaring body | `defer` | `errdefer` |
| --- | --- | --- |
| Successful return or fallthrough | Run | Skip |
| Returned `Err` or propagated result error | Run | Run |
| Escaping raise or panic | Run | Run |
| Inner error handled while the declaring body continues | Wait | Wait |
| [Process abort](0047-abort.md) | Skip | Skip |

Start with the same placement rules as `errdefer`. A `break` from
grep's read loop leaves the function active. A suspended task also
retains its owners. A function that runs forever may never reach the
release. Task cancellation remains open.

For different owners, run applicable releases in reverse declaration
order. A single list in the compiler suffices. For example, a builder
can return the output while always freeing scratch space.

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

The [experiment](../research/complexity/defer.py) rewrites the actual
grep loop in memory. It replaces the outer `attempt` and final free
with one function-level `defer`. It keeps the loop in place. The
original and rewritten forms each release once on successful and
failed searches. The rewrite also releases once on early return,
panic and raise. A direct abort skips cleanup. An inner error followed
by abort leaves the outer release unexecuted.

The model rejects five edits involving a second declaration, a move
to a helper, a move into a result, a manual free and an overwrite.
It tracks one unshadowed name and explicit moves. It does not resolve
method receivers, verify borrows, check types or model two owners.
Test the scratch example, a returned view and a consuming method
when the compiler can check those properties.
