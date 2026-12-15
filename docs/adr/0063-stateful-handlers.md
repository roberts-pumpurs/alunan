# 0063. Borrow caller state for one handled expression

Status: Accepted for the prototype

## Context

Can grep collect a matching line without writing to stdout? Which call
changes the caller's byte count?

```sh
rg -n 'handler Capture|with Capture|Output\.line|out\[|used \+=|let mut n' examples/capture.alu
```

The [collector](../../examples/capture.alu) runs the same `report` as
the [terminal example](../../examples/line.alu). Follow `Output.line` to
the handler selected in `main`. A search for `n` alone misses the writes.
The second argument at the installation site binds `n` to `used` in
the handler.

## Decision

Declare state on the handler. Pass each mutable borrow explicitly at
the installation site. Keep the [effect](0001-typed-effects.md) and
its operation signatures independent of the handler's storage.

```alunan
let mut buffer = [0u8; 8192];
let mut n = 0;
let found = (handle report(line, pattern) with Capture(&mut buffer, &mut n))?;
```

`handler Capture(out: &mut [u8], used: &mut usize) implements Output`
gives every method access to the same two locals. The borrow covers
the whole handled expression, including argument evaluation and calls
through helpers. Reject an immutable binding, duplicate borrow or
direct access by the caller inside the expression. A method can lend
its own capture to a nested handler for a shorter scope.

The caller regains access when the expression ends. An error preserves
earlier writes. The collector checks capacity for a complete line plus
one newline before changing either local. It returns `WriteError.Full`
if the line will not fit. Other handlers can choose a different policy.

## Implementation and limits

The [borrow check](../../src/adr_0063_stateful_handlers/mod.rs) compares
backing arrays during lowering. A named mutable slice can supply
a capture. Its parent and siblings stay reserved for the whole
expression. The
[interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
resolves each capture to the installing frame's slot. It needs no
runtime borrow flags. [Loan analysis](0060-loan-analysis.md) checks
uses before and after the installation. The compiler still rejects
two captures of disjoint ranges in the same array.

Handlers can borrow `usize` counters, fixed byte arrays and
[buffers with their allocators](0004-allocation.md#runnable-prototype).
The interpreter limits each array to 1 MiB. Rust provides storage for
interpreter frames and their arrays. An Alunan write into that storage needs no allocator.

Check [indices and arithmetic](0041-indexing-and-arithmetic.md) inside
each method for every possible starting count and capacity. After
`handle`, the checker retains the fixed length and forgets the previous
counter value. A caller may need to check the count again even when
the expression made no requests.

The [tests](../../src/adr_0063_stateful_handlers/tests.rs) cover multiple
requests, nested handlers, error exits, stale index bounds and a match
that fills all 8192 bytes including the newline. The [collector](../../examples/capture.alu) starts with an empty buffer
on each line. A [streaming entry point](0064-streaming-input.md) can
keep state across reads.
