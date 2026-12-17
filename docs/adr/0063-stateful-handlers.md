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
the handler selected in `visit`. A search for `n` alone misses the writes.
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

## Shared captures

[ADR 0147](0147-outbound-task-streams.md) adds shared captures of plain
records. The declaration and installation both use `&`. A shared
handler and its caller can read the same fields during the expression.

## Borrowing a record

Can the simulated lamp retry a failed write without the caller noticing?

```sh
rg -n 'struct Lamp|RecordOutput|lamp.writes|Fault.Write' examples/weather/simulation
rg -n 'lend_receiver|forget_written_fields' src/adr_0036_compiler_architecture
```

Follow [cycle](../../examples/weather/simulation/src/main.alu) through
[sample](../../examples/weather/station/src/lib.alu) to the installed
handler. The handler records the request before it reports a failure.
The caller can inspect the same record after the loan ends. Counting
up to two distinguishes a retry from the single attempt the caller expects.

Allow a handler to borrow a whole mutable record with no borrowed
views or owned resources. Use the same field permissions as a call
taking `&mut Lamp`. Keep the loan through the handled expression.
Another installation can borrow a different lamp or borrow this lamp
after the expression finishes.

The checker forgets prior bounds on every writable field when the
handler takes the loan. A request can change a field and then fail.
Checking only the normal return would leave a stale bound on the error
path. The caller may have to check the field again even if this
particular run made no requests.

## Implementation and limits

In [handler-slices.alu](../../tests/programs/handler-slices.alu),
`Two` borrows the prefix and suffix of one array. The
[installer](../../src/adr_0063_stateful_handlers/mod.rs) rejects the
same binding twice and a parent paired with its child. For sibling
slices, [loan analysis](0060-loan-analysis.md) keeps both borrows live
through installation and checks [their ranges](0055-disjoint-borrows.md).
An [overlap](../../tests/programs/handler-slices-overlap.alu) can occur
when `mid` is one.

In [handler-sibling.alu](../../tests/programs/handler-sibling.alu),
search for `fill(right)` and `Left(&mut left)`. The helper writes the
suffix while the handler writes the prefix. The caller must take both
slices before installing the handler. Direct access to the captured
binding, a child of that binding or its parent remains illegal until
the expression ends. The same check applies to nested installations.
Starting the [suffix at zero](../../tests/programs/handler-sibling-overlap.alu)
would let both writes reach byte zero.

Run `cargo test --locked -- handler_slices handler_sibling`. The tests
compare all 100 pairs of ranges in a three-byte array with their byte
sets, in both orders, for two captures and for a capture beside an
argument. Each native program keeps the three guards in the source.
Neither needs a test for overlap.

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
on each line. A [stream loop](0064-streaming-input.md) can
keep state across reads.
