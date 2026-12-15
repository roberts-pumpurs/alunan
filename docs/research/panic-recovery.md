# Can grep catch a panic and still release its buffer?

After [grep](../../examples/grep.alu) reads `b"ba"`, the next read
supplies `b"rk\n"`. Suppose a helper panics while inspecting the second
chunk. The first chunk still belongs to `search`. Can the caller
recover without an implicit destructor?

## Where the catch goes

The [experiment](complexity/panic.py) parses grep four times with one
extra call to `validateChunk`. The helper borrows bytes and can return
`Unit` or raise `Panic`. The local catch converts a panic to an error.
The following `?` returns that error from `search`. Two variants
check the empty buffer just before `defer` to test what happens
when a failure precedes the declaration.

| Change to the search | Path on failure | Calls to `Buffer.free` on that path |
| --- | --- | --- |
| Check after a read. Let the caller catch. | Panic leaves `search`. | 1 |
| Check after a read. Catch locally and use `?`. | Error leaves `search`. | 1 |
| Check before `defer`. Let the caller catch. | Panic leaves `search`. | 0 |
| Check before `defer`. Catch locally and use `?`. | Error leaves `search`. | 0 |

The last two variants lose the owner even though the buffer is empty.
The checker must reject both. Once execution reaches `defer`, the
release runs whether the caller or `search` catches the panic.

Run the experiment at the repository root.

```sh
uv run --script docs/research/complexity/panic.py
```

The [finite model](complexity/cleanup.py) explores both sides of branches
and follows loop exits until it finds no new release counts. It tracks
one owner. It stops at the function exit for an outer catch. It models
the combined expression `(handle ... with CatchPanic)?` as one operation
and treats only `validateChunk` as capable of panic. It does not check
types, derive effects across calls or execute Alunan. The inputs above
illustrate one path. The model does not inspect actual bytes.

## Where a scheduled release runs

The same script checks four variants of a builder that schedules
[`errdefer Buffer.free(move pending, alloc)`](../adr/0051-error-cleanup.md)
and returns the buffer on success. A forwarded panic and a caught
panic propagated as an error each run the release once. Handling the
error inside a nested `attempt` lets the function transfer the buffer
without freeing it. Deliberately adding a premature free produces
two releases on the panic path. The ownership checker must reject
that program.

The model starts after acquisition and counts releases. It cannot
prove that a move is valid, inspect an explicit return value for
`Err` or determine whether the allocator is still available.

## What research languages check

### Links checks how often a handler can continue

A continuation is the work left between an operation and its handler.
For a catch around the whole search, that work includes freeing the
buffer. A panic discards it. A handler that replays it could free the
buffer twice. Restricting a handler to *at most once* still permits zero.

In [Soundly Handling Linearity, sections 2 and 4](https://arxiv.org/pdf/2307.09383),
Tang and colleagues show a file closed twice and describe their fix in
Links. They track which operations require the handler to continue
exactly once when the remaining work owns resources. Their more
expressive inference system is a separate research result. We can
test a smaller rule for Alunan because a panic always discards the
remaining work up to its catch.

[Brachthäuser and Leijen's file example](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/11/qualified-effect-types-2018.pdf#page=3)
illustrates the same problem with callbacks. Their type checker infers
a restriction on the callback's effects so it cannot throw past the
close or repeat it. For Alunan, checking the body of `search` alone
would miss a panic introduced by a caller's choice of reader.

### Effekt shows what a catch adds to a handler

[Effekt's file example](https://effekt-lang.org/docs/concepts/effect-handlers)
transfers control to a handler that can finish without resuming the
failed call. Alunan's first [service handlers](../adr/0001-typed-effects.md)
return a reply to the call. A catch needs a new control rule even if
we reuse the spelling `handle ... with`. An operation returning
`Never` cannot accept an ordinary reply.

### PacLang++ gives the handler ownership

[Austral's account of PacLang++](https://austral-lang.org/spec/spec.html#linear-types-exceptions-prior)
describes the compiler transferring live packets to the catch. Two
throw sites pose a problem when one owns a packet and the other owns
two. In grep the analogous difference is a panic before or after a
buffer moves. The handler would need to know which resources arrived.
An explicit `Result` variant can express each case in the source.
This account is secondary. I could not verify the original PacLang++
paper directly.

### Koka and Linear Haskell arrange cleanup

[Koka's `finally`](https://koka-lang.github.io/koka/doc/book.html#sec-with-finally)
lets the author supply an action that runs even when a handler never
resumes. The [GHC linear types proposal](https://ghc-proposals.readthedocs.io/en/latest/proposals/0111-linear-types.html#non-termination-exceptions-catch)
sketches a different approach. Its `RIO` library registers release
actions in a table and runs the outstanding ones on failure. That table
belongs to the library design. A linear argument alone supplies no
such cleanup.

[Congard, Munch-Maccagnoni and Douence, ESOP 2026](https://link.springer.com/chapter/10.1007/978-3-032-22720-1_8)
give a formal account of exceptions and resource safety. Their ordered
calculus uses destructors during unwinding and restricts exception
payloads to values without resources. Alunan could adopt the payload
restriction independently. Automatic unwinding would still need a
policy for a [second failure during close](../adr/0018-finish.md).

## What ownership alone misses

A helper could update a buffer's length, panic before writing its bytes
and leave the caller holding the only owner. Counting releases cannot
prove the length is valid. Rust's [`UnwindSafe` documentation](https://doc.rust-lang.org/std/panic/trait.UnwindSafe.html)
explains how a catch can expose a broken invariant. Even an intact
buffer says nothing about bytes already sent to a pipe.

[ADR 0048](../adr/0048-panic-recovery.md) starts with read-only
validation. [ADR 0049](../adr/0049-typed-raise.md) extends the same
ownership rule to user-defined errors.

## Three calls in the compiler

Run the [comparison](pilot/panic.py) on arm64 macOS from the repository root.

```sh
cargo build --locked --release
python3 docs/research/pilot/panic.py
```

[The Panic version](../../tests/programs/panic-depth.alu) declares
`-> Unit needs Panic` on all three functions. [The Result version](../../tests/programs/result-depth.alu)
declares `-> Result<Unit, PanicInfo>`. Both mark the two forwarding
calls with `?`. The caller matches the result. Only the Panic version
needs `handle ... with CatchPanic` at that site.

On Apple Clang 21.0.0 with SDK 27.2 and `-O2`, both engines returned
1, 2, 3 and 0 for zero through three arguments. Each C dump contained
eight branches in the generated functions, including two propagation
tests. The executables each occupied 33,432 bytes. Their 76 bytes of
`__text` matched instruction for instruction. The Panic source occupied
575 bytes and the Result source 621 bytes.

Use the same tagged return for both in the compiler. This comparison
covers direct calls with scalar results. A mixed call carries an extra
tag to distinguish [two identical error codes](../../tests/programs/panic-mixed.alu).
The measurement says nothing about the cost of that tag or indirect calls.
