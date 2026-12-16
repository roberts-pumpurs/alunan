# 0051. Schedule infallible error cleanup with errdefer

Status: Accepted

## Context

If validation fails, where does the buffer get freed? If it succeeds,
can the caller still use the buffer? Search the example below and
compare it with the [explicit match](0049-typed-raise.md#who-owns-the-buffer).

```sh
rg -n 'makeBuffer|errdefer|Buffer\.free|move buffer|checkPattern' docs/adr/0051-error-cleanup.md
```

The release appears beside the acquisition. To find when it runs,
follow each exit after the declaration and identify which function
or `attempt` it leaves.

## Decision

Use Zig's `errdefer` spelling for an explicit release on failure.
Agents familiar with Zig can recognize the pattern and find the
release by searching for the same keyword. Alunan also checks
ownership on paths that raise an error or panic.

```text
type BuildError = OutOfMemory | PatternError

fn build<A>(alloc: &mut Allocator<A>)
    -> Result<Buffer<A>, BuildError> needs Alloc<A>, Free<A> {
    let buffer = makeBuffer(alloc)?
    errdefer Buffer.free(move buffer, alloc)

    (handle checkPattern(buffer.bytes()) with Catch<PatternError>)?
    Ok(move buffer)
}
```

If allocation fails, execution never reaches `errdefer`. The declaration
schedules the release. The move happens when the release runs, so
validation can borrow the bytes. On failure, the catch produces
`Err(error)` and the trailing `?` returns it through the release.
Success transfers the buffer to the caller.

### Which exits run the release?

Declare `errdefer` directly inside a function or a typed
[`attempt`](0016-typed-blocks.md). Each declaration belongs to its
innermost such body. Only declarations already reached can run.
[`defer`](0052-defer.md) can also appear in branches and loop bodies.

| Path after the declaration | Run the release? |
| --- | --- |
| The body exits with `Err`, including through `?` | Yes |
| A nested `attempt` returns `Err` and the enclosing body continues | No |
| A [raise](0049-typed-raise.md) or [panic](0048-panic-recovery.md) escapes the body | Yes, before the outer handler receives control |
| A local catch recovers and the body returns `Ok(move buffer)` | No |
| The process [aborts](0047-abort.md) | No |

An explicit `return Err(move e)` from inside an `attempt` leaves both the
block and the function. Run applicable releases from the inside out.
A local `Err` that exits only the block runs only the block's releases.
If the function later propagates that error, its own releases run then.

A helper can also forward the raise directly. In this version the
[marker](0050-explicit-propagation.md) on `checkPattern` forwards
`PatternError` to a matching handler. The allocator failure still
returns an ordinary `Err`.

```text
fn buildRaising<A>(alloc: &mut Allocator<A>)
    -> Result<Buffer<A>, OutOfMemory> needs Alloc<A>, Free<A>, Raise<PatternError> {
    let buffer = makeBuffer(alloc)?
    errdefer Buffer.free(move buffer, alloc)
    checkPattern(buffer.bytes())?
    Ok(move buffer)
}
```

A caller of `buildRaising` must catch the raise before applying `?`
to the returned result. The first version of `build` keeps the
caller's error handling simpler.

### What the compiler checks

- Require an infallible release returning `Unit`. Reject a fallible
  close or a release that can raise, panic or abort. Keep a fallible
  close explicit and use [`finish`](0018-finish.md) to preserve both
  failures.
- Check every exit against [the ownership rules](0014-explicit-cleanup.md).
  Reject a scheduled free after a prior move, a second free, a
  conflicting borrow or an unavailable allocator. On success the
  program must still release or transfer each owner.
- Include the release's [`Free<A>`](0028-resource-effects.md) effect
  in the function signature. Put the release on the applicable error
  paths in the [checked control flow](0036-compiler-architecture.md).
  No runtime cleanup registry is required.

### Multiple owners

Run releases in reverse declaration order.

```text
let left = makeBuffer(alloc)?
errdefer Buffer.free(move left, alloc)
let right = makeBuffer(alloc)?
errdefer Buffer.free(move right, alloc)
(handle checkPair(left.bytes(), right.bytes()) with Catch<PatternError>)?
Ok((move left, move right))
```

If the second allocation fails, release only `left`. If validation
fails, release `right` and then `left`. A successful return transfers
both. The reader must trace the declarations backwards to find the
release order.

### Following both owners through a call

In [the executable example](../../tests/programs/buffer-pair.alu),
search for `errdefer` in `build`. A failed validation releases
`right` before `left`. Success transfers both buffers to `send`.
Follow `reverse(move pair)` to check the binding order. The caller
schedules its own releases and frees `left` first, even when either
write fails.

The compiler uses the same ownership checks and layout as a struct
with two storage fields. The pair itself needs no allocation. Both
positions currently require the same allocator. Either can hold a
`String` or a `Buffer`. In [the finish example](../../tests/programs/buffer-pair-finish.alu),
a failed close puts both owners in `FinishError.Cleanup`. The caller
can inspect them through a shared borrow before consuming the error.

Run `cargo test --locked buffer_pair`. The tests fail each allocation
in turn and check the release order in the interpreter and native code.
The compiler rejects [a lost owner](../../tests/programs/buffer-pair-lost.alu),
[a stale view](../../tests/programs/buffer-pair-stale.alu) and
[mixed allocators](../../tests/programs/buffer-pair-identity.alu).

## When to use ordinary library code

A library can still offer a method that checks one buffer and returns
it on success.

```text
let buffer = makeBuffer(alloc)?.keepIfValid(checkPattern, Buffer.free, alloc)?
Ok(move buffer)
```

The caller must inspect `keepIfValid` to see which failures it covers.
After the method succeeds, an unrelated failure requires another
cleanup decision. One `errdefer` covers both checks in the same body.
It also covers the failure of the second allocation in the pair above.

[Grep](../../examples/grep.alu) uses [ordinary `defer`](0052-defer.md)
because `search` owns `pending` until it exits. The caller receives
`Ok(found)` on success. An `errdefer` alone would leak the buffer
on that path.

## Checks for the prototype

The [Zig experiment](../research/typed-raise.md#what-zig-cleans-up)
checks both approaches on allocation failure, validation failure,
success and failure at a later check. It covers ordinary error returns.
The [one-buffer model](../research/panic-recovery.md#where-a-scheduled-release-runs)
also counts releases across a catch, a forwarded panic and a nested
`attempt`.

- Check the release order for both buffers. Move `left` elsewhere
  before the second allocation and reject the resulting error path.
- Recover from an inner `attempt` error and keep using the outer
  buffer. Then propagate the error instead and check one outer free.
- Inject a raise and a panic separately. Verify that an outer handler
  observes the release. A local recovery must preserve the owner.
- Reject `errdefer File.close(move file)` when the close can fail.
  Reject a success path that abandons the owner.
