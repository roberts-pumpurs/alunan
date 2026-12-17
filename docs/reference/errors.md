# Recoverable errors

This chapter of the [Alunan language reference v1](README.md) covers
ordinary functions that return [`Result<T, E>`](../adr/0009-recoverable-errors.md).
A call produces either `Ok(value)` with a value of type `T` or
`Err(error)` with a cause of type `E`. The caller decides whether to
keep the result, handle it or return the error.
[ADR 1205](../adr/1205-error-conformance.md) traces the examples.

## Forward a cause with `?`

In the [task graph](../../examples/task-graph/src/graph.alu), `edge`
looks up a task name and checks its byte range.

```alu
let name = required(reference(data, i, 0))?;
let limit = nameEnd(data, name.start, name.end)?;
```

Each `?` evaluates its operand once. On success it yields the value
inside `Ok`. On failure it returns the same error, including its payload,
from the nearest enclosing [`attempt`](../adr/0016-typed-blocks.md)
or, in these examples, from the function.
If `required` returns `Err(GraphError.At(7, Problem.InvalidSpan))`,
`edge` returns that error without calling `nameEnd` for this name.
The success types can differ. Here `required` returns a `Span` on
success and `edge` returns a `usize`.

The enclosing result must admit every possible error of the operand.
An [error union](../adr/0017-union-types.md) can do this. For example,
[`openIssuesCsv`](../../examples/document-records/src/export.alu) declares
`DecodeError | CsvError`. Its two calls with `?` preserve the distinction
between a malformed record and a full output buffer.

## Convert a cause with `match`

The [lookup callback](../../examples/task-graph/README.md#describe-the-graph)
returns `Result<Span, Lookup>`. A bare `reference(data, i, 0)?` cannot
supply a `GraphError`. The [`required` function](../../examples/task-graph/src/graph.alu)
chooses the conversion.

```alu
fn required(result: Result<Span, Lookup>) -> Result<Span, GraphError> {
    match move result {
        Ok(span) => Ok(move span),
        Err(Lookup.End) => Err(GraphError.At(0, Problem.InvalidSpan)),
        Err(Lookup.Invalid(at)) => Err(GraphError.At(at, Problem.InvalidSpan)),
    }
}
```

An [exhaustive match](../adr/0020-pattern-matching.md) covers every
possible input. Here the two error arms distinguish an absent name
from an invalid one. The conversion keeps the offset for an invalid
name but loses the distinction between `End` and `Invalid(0)`.

The two [moves](ownership.md#moves) transfer different values.
`match move result` consumes the named result on either path.
`Ok(move span)` transfers the success record into a fresh result.
`Span` declares `implements Copy`, so `Ok(copy span)` also works.
`Ok(span)` would copy a record implicitly and fails checking.

A successful result can itself contain a [payload enum](../adr/0511-record-payloads.md).
In `openIssuesCsv`, `nextIssue(...)?` yields a `Step`.
`match move step` consumes that enum. Only `Step.Record(row)` supplies
a record to `move row`. `Step.End` returns the number of bytes written.

## Exit with `let else`

In [`csvRow`](../../examples/document-records/src/csv.alu), the
[formatter](../../src/library/formatInto.alu) reports `Full`.
The caller chooses `CsvError.Full` for its own return type.

```alu
let Ok(digits) = formatInto(id, &mut dest[0..remaining - quotes]) else {
    return Err(CsvError.Full);
};
```

[`let Ok(name) = ... else { ... };`](../adr/0227-let-else.md) accepts
a call or `move` of a saved result. Only success binds the name and
continues after the declaration. The failure block has no binding for
the cause. Every path through it must leave before the next statement.
Use `match` when the exit depends on the cause. The checker rejects
`?` on the initializer because it would forward the error before the
pattern could inspect the result.

## Rejected edits

The [checker cases](../../tests/conformance/errors/checker.py) first
check each original source. For each edit below, `check --json` exits 1.
The tests compare the full [v1 diagnostic](../adr/0700-check-diagnostics.md),
including the path and zero-based, end-exclusive UTF-8 byte ranges.
The wording describes this compiler version.

| Original expression | Edit | Expected labels |
| --- | --- | --- |
| `required(reference(data, i, 0))?` | Remove the call to `required`. | The `?` cannot propagate `Lookup`. The related label covers the signature of `edge`. |
| `match move result` | Omit `move`. | The error covers `result`. |
| `Ok(move span)` | Omit `move`. | The error covers `span` in the constructor. An explicit `copy` passes. |
| `match move result` | Delete the `Lookup.Invalid` arm. | The error covers the match and names `Err(Lookup.Invalid(_))`. |
| [`match move step`](../../tests/programs/issue-step.alu) | Omit `move`. | The error covers `step` and suggests a move or a borrowed match. |
| `let Ok(digits) = formatInto(...)` | Append `?` to the call. | The error covers `?`. |
| `else { return Err(CsvError.Full); }` | Use `else {}`. | The error covers `else {}` and points to `Ok(digits)`. |

## Observable exits

A returned error skips the rest of the function on that path.
Earlier writes remain visible. The same [cleanup rules](ownership.md#deferred-cleanup)
apply to an explicit error return and a return through `?`.
The [ownership cases](../../tests/conformance/ownership/cleanup.py)
check which releases run after a failed allocation.

The [preview caller](../../tests/conformance/errors/exits/preview.alu)
formats one row per argument with `csvRow`. It prints each complete row
with a single newline. On failure, `preview` converts `CsvError.Full`
to `ExportError.Rejected(id)`. The `?` in `exportRows` forwards that
cause unchanged. `main` uses the ID to print the rejected title to
stderr and chooses status 1.

The [exit cases](../../tests/conformance/errors/exits.py) change only
the row buffer size. The interpreter and native executable must both
produce these bytes. An empty string denotes no output.

| Row capacity | Arguments | Status | Stdout | Stderr |
| --- | --- | ---: | --- | --- |
| 6 or 7 bytes | `ok x` | 0 | `1,ok\n2,x\ndone\n` | `""` |
| 6 bytes | `ok abc long x` | 1 | `1,ok\n` | `abc\n` |
| 7 bytes | `ok abc long x` | 1 | `1,ok\n2,abc\n` | `long\n` |

Both failures skip the final `x` and the success message. The first
retains one row and the second retains two.

## Run the cases

Set `ALUNAN` to an absolute compiler path. Run the
[error suite](../../tests/conformance/errors/run.py) from the checkout
root with Python 3 and the [host build tools](../../tests/conformance/README.md).

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -B tests/conformance/errors/run.py
```

The runner uses private temporary directories for sources, binaries,
home and caches. It clears `PATH` for interpreter runs.

## Coverage limits

The compiler remains experimental. These cases cover ordinary returns
on a 64-bit host. They omit `attempt` blocks,
[raises and panics](../adr/0050-explicit-propagation.md), errors that
own resources and failures of the output streams. The suite does not
exercise WASI, boards or MLIR.
