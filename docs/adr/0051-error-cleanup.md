# 0051. Return a checked buffer or release it on failure

Status: Proposed

## Context

Who frees the buffer if the second check fails? Does a successful
check transfer the buffer or release it? Compare both versions below
with the [explicit match](0049-typed-raise.md#who-owns-the-buffer).

```sh
rg -n 'makeBuffer|Buffer.free|move buffer|keepIfValid|errdefer|checkPattern' docs/adr/0051-error-cleanup.md
```

Both versions name the allocator and the release. Both return
`Result<Buffer<A>, OutOfMemory | PatternError>` and require
`Alloc<A>, Free<A>`. Both use the same read-only validator, which
can raise `PatternError`.

## A. Name the release next to the acquisition

```text
let buffer = makeBuffer(alloc)?
errdefer Buffer.free(move buffer, alloc)
(handle checkPattern(buffer.bytes()) with Catch<PatternError>)?
Ok(move buffer)
```

The proposed `errdefer` schedules the move for an error exit. Moving
at the declaration would make the borrow on the next line invalid.
If allocation fails, execution never reaches the declaration. If
validation succeeds, the caller gets the buffer. A failed check
becomes an `Err` at the catch. The final `?` returns that error
through the scheduled release.

For this experiment, attach the release to the enclosing function or
typed `attempt` block in which it is declared. Start with declarations
directly in those bodies. Follow the destination of each exit.

| Path after registration | Run the release? |
| --- | --- |
| The protected function or block produces `Err`, including via `?` | Yes |
| A nested `attempt` produces `Err` and the protected code continues | No |
| A raise or panic escapes the protected body | Yes, before control reaches the outer handler |
| A local catch recovers and the body returns `Ok(move buffer)` | No |
| The process aborts | No |

A return that bypasses an inner block still needs an ownership check.
Reject any path that abandons an owner or schedules a second use of
a moved buffer. For example, transferring the buffer and then returning
an unrelated error would make the scheduled free invalid. The checker
must also verify the allocator is available when the release runs.

A programmer could replace the catch with `checkPattern(buffer.bytes())?`
and declare `Raise<PatternError>` on the function. Under the
[marker proposal](0050-explicit-propagation.md), that raise bypasses
`attempt`. Running the release on the way out requires the compiler
to account for these exits too.

## B. Give a library method the owner for the duration of a check

```text
let buffer = makeBuffer(alloc)?.keepIfValid(checkPattern, Buffer.free, alloc)?
Ok(move buffer)
```

No closure is required. `makeBuffer(alloc)?` produces a fresh owner.
The method borrows its bytes for the named validator, then either
returns the owner or frees it. The outer `?` runs after that decision.
Here is the method as a function with its receiver first.

```text
fn keepIfValid<A, E>(
    buffer: Buffer<A>,
    check: fn(Bytes) -> Unit needs Raise<E>,
    release: fn(Buffer<A>, &mut Allocator<A>) -> Unit needs Free<A>,
    alloc: &mut Allocator<A>
) -> Result<Buffer<A>, E> needs Free<A> {
    let checked = handle check(buffer.bytes()) with Catch<E>
    match move checked {
        Ok(()) => Ok(move buffer)
        Err(error) => {
            release(move buffer, alloc)
            Err(move error)
        }
    }
}
```

Search for `keepIfValid` to see the match. The method performs it
once for every caller. It handles only the declared raise. A callback
that can also panic would need to handle that panic before returning
to this method. The method cannot free the buffer after control has
already escaped it.

[`using`](0015-chained-cleanup.md) always releases the owner after
the callback. Here the owner survives success. Writing an ordinary
`.onError(Buffer.free(move buffer, alloc))` instead would evaluate
the free when passing the argument. Delaying that expression would
need a closure or a new evaluation rule.

## A second failure distinguishes the designs

Add `checkEncoding` immediately before the final `Ok`. In A, the
existing release covers its failure. In B, `keepIfValid` has already
returned the buffer. An unprotected early return must fail the
[ownership check](0014-explicit-cleanup.md).

If both checks borrow bytes and raise the same error type, pass one
named function to the method.

```text
fn checkAll(bytes: Bytes) -> Unit needs Raise<PatternError> {
    checkPattern(bytes)?
    checkEncoding(bytes)?
}

let buffer = makeBuffer(alloc)?.keepIfValid(checkAll, Buffer.free, alloc)?
Ok(move buffer)
```

This works well for a series of checks on the same bytes. It is
less convenient for work that needs several owners or must interleave
validation with I/O. A release that can itself fail still needs
[`finish` or explicit handling](0018-finish.md) in both designs.

## When two owners must survive together

Suppose a loader validates a pair of buffers and returns both.

```text
let left = makeBuffer(alloc)?
errdefer Buffer.free(move left, alloc)
let right = makeBuffer(alloc)?
errdefer Buffer.free(move right, alloc)
(handle checkPair(left.bytes(), right.bytes()) with Catch<PatternError>)?
Ok((move left, move right))
```

Try running the most recently scheduled release first. If the second
allocation fails, only `left` needs freeing. If the pair fails validation,
release `right` and then `left`. A successful return transfers both.
The reader has to follow both registrations in reverse order.

Two independent calls to `keepIfValid` cannot cover this case. The
first call has already transferred `left` back before the second
allocation can fail. The library version needs explicit handling of
that failure and a separate match for the pair, or a helper that
takes responsibility for both acquisitions.

## Recommendation and evidence

Try B first for the buffer API. It uses a named validator and the
existing catch and move rules. Keep A open for code that has several
unrelated failure sites after acquisition, such as the pair above.

The [Zig experiment](../research/typed-raise.md#what-zig-cleans-up)
compares both strategies on four paths. It tests error returns.
The rules for escaping raises, panics and local `attempt` blocks
above are Alunan proposals.
