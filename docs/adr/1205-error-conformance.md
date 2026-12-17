# 1205. Check the cause and the work a failed call skips

## Why can the same lookup end a list or fail the task graph?

```sh
rg -n 'fn (required|edge)|Lookup\.|required\(reference|nameEnd\(' examples/task-graph/src/graph.alu
```

In [`edge`](../../examples/task-graph/src/graph.alu), a positive slot
asks for a dependency. `Err(Lookup.End)` means there are no more
dependencies, so `edge` returns `Ok(count)`. Inside the search loop,
slot zero asks for the name of a declared task. That name must exist.
[`required`](../../examples/task-graph/src/graph.alu) converts the same
`End` to `GraphError.At(0, Problem.InvalidSpan)`.

Follow the slot number and the [callback contract](../../examples/task-graph/README.md#describe-the-graph)
to tell which rule applies. A search for `InvalidSpan` finds the
conversion but misses the `?` that forwards its result. A search for
`?` alone misses the decision to accept the end of the list.

## Decision

Pair the [v1 error rules](../reference/errors.md) with
[checker cases](../../tests/conformance/errors/checker.py) and
[observable exits](../../tests/conformance/errors/exits.py).
Check which errors the caller admits before testing which one arrives.

```sh
rg -n 'fn success_type|allowed.contains|cannot propagate' src/adr_0009_recoverable_errors.rs
rg -n 'Kind::Try\(inner, question\)|Exit::Propagate|self.cleanup\(0, true' src/adr_0036_compiler_architecture/lower.rs
rg -n 'fn let_else|MatchUse::LetElse|failure block must' src/adr_0036_compiler_architecture/lower/matching.rs
```

[`success_type`](../../src/adr_0009_recoverable_errors.rs) checks
that the destination accepts the source errors.
[Lowering](../../src/adr_0036_compiler_architecture/lower.rs) sends
only the success path to the next expression. Follow the failure path
through cleanup to the return. In a [`let else` declaration](../../src/adr_0036_compiler_architecture/lower/matching.rs),
the compiler checks the failure block separately. An empty block would
reach the next statement without binding the success value.

```sh
rg -n 'let Ok\(digits\)|formatInto|CsvError' examples/document-records/src/csv.alu src/library/formatInto.alu
```

The [CSV writer](../../examples/document-records/src/csv.alu) names
`CsvError.Full` in the failure block. To find the discarded cause,
read the [formatter's return type](../../src/library/formatInto.alu).
A new formatter error would take the same exit. Removing one of the
explicit `Lookup` arms in `required` leaves a case uncovered.
The test checks the diagnostic on the whole match.

Use the current graph and CSV source in the checker. This keeps the
examples tied to the code that callers use. Renaming a binding can
require a change to the text the test searches for.

## Which row failed when the command returned 1?

```sh
rg -n 'preview\(|Rejected|Stdout|Stderr' tests/conformance/errors/exits/preview.alu
rg -n 'framing|remaining|formatInto' examples/document-records/src/csv.alu
rg -n 'mutant|PATH|formatter' tests/conformance/errors/exits.py
```

The [preview](../../tests/conformance/errors/exits/preview.alu) takes
`ok abc long x`. A six-byte row has room for the three bytes of `abc`,
a comma and the two bytes of `\r\n`. The formatter gets zero bytes
for the ID. The failure block returns `CsvError.Full`. The match in
`preview` attaches ID 2. Follow `preview(...)?` to the match in `main`
to see why stderr contains `abc`.

The [mutation](../../tests/conformance/errors/exits.py) adds one byte
of space. Row 2 now fits. Row 3 fails for the same reason, and stderr
contains `long`. Compare both streams with fixed expectations. The
status alone misses the extra row on stdout. Stdout alone misses a
wrong ID in the forwarded cause.

Importing `core::fmt::formatInto` selects native execution for this
program under `alunan run`. The test substitutes the current formatter
source and removes module visibility modifiers. Both engines use that
standalone program. An empty `PATH` prevents an interpreter run from
building a native executable. This comparison omits package resolution.
The checker cases keep the original import.
