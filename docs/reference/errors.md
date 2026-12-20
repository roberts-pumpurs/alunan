# Recoverable errors

```alu
type LookupError = Overflow | BoundsError;

fn readAt(bytes: Bytes, base: usize, offset: usize) -> Result<u8, LookupError> {
    let i = checkedAdd(base, offset)?;
    let byte = getByte(bytes, i)?;
    Ok(byte)
}
```

Run [checked-offsets.alu](../../tests/programs/checked-offsets.alu) with `alunan run tests/programs/checked-offsets.alu` on a 64-bit host.

| Call | [Result](../adr/0009-recoverable-errors.md) |
| --- | --- |
| `readAt(b"ark", 1, 1)` | `Ok(b'k')` |
| `readAt(b"ark", 1, 2)` | `Err(BoundsError)` |
| `readAt(b"ark", 18446744073709551615, 1)` | `Err(Overflow)` before any read |

## Forward a cause with `?`

```alu
let name = required(reference(data, i, 0))?;
let limit = nameEnd(data, name.start, name.end)?;
```

In the [task graph](../../examples/task-graph/src/graph.alu), an error from `required` skips `nameEnd`.
Each `?` evaluates once. It unwraps `Ok` or returns the original error and payload from the nearest [`attempt`](../adr/0016-typed-blocks.md) or function.

Success types can differ. Here `required` yields a `Span` and `edge` yields a `usize`.
The enclosing result must admit every possible error. [`openIssuesCsv`](../../examples/document-records/src/export.alu) uses the [union](../adr/0017-union-types.md) `DecodeError | CsvError` to distinguish malformed input from a full buffer.

## Convert a cause with `match`

```alu
fn required(result: Result<Span, Lookup>) -> Result<Span, GraphError> {
    match move result {
        Ok(span) => Ok(move span),
        Err(Lookup.End) => Err(GraphError.At(0, Problem.InvalidSpan)),
        Err(Lookup.Invalid(at)) => Err(GraphError.At(at, Problem.InvalidSpan)),
    }
}
```

The [callback](../../examples/task-graph/README.md#describe-the-graph) returns `Lookup` errors.
[`required`](../../examples/task-graph/src/graph.alu) converts them to `GraphError`.
The [exhaustive match](../adr/0020-pattern-matching.md) preserves the offset but maps `End` and `Invalid(0)` to the same error.

`match move` consumes the result. `Ok(move span)` [transfers](ownership.md#moves) the record.
`Ok(copy span)` works because `Span` implements `Copy`.

```alu
let issue = match move step {
    Step.Record(row) => move row,
    Step.End => { return Ok(used); },
};
```

In `openIssuesCsv`, `nextIssue(...)?` yields a [payload enum](../adr/0511-record-payloads.md). End of input succeeds with the byte count.

## Exit with `let else`

```alu
let Ok(digits) = formatInto(id, &mut dest[0..remaining - quotes]) else {
    return Err(CsvError.Full);
};
```

[`csvRow`](../../examples/document-records/src/csv.alu) maps [formatter failure](../../src/library/formatInto.alu) to `CsvError.Full`.
[`let else`](../adr/0227-let-else.md) accepts a call or a moved result.
Only success binds `digits`. Every failure path must exit. Use `match` to inspect the cause.

## Rejected edits

[These edits](../../tests/conformance/errors/checker.py) make `check --json` exit 1. The suite compares [v1 diagnostics](../adr/0700-check-diagnostics.md) including UTF-8 byte ranges.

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

```alu
let n = match csvRow(id, title, &mut row) {
    Ok(count) => count,
    Err(CsvError.Full) => { return Err(ExportError.Rejected(id)); },
};
```

The [preview](../../tests/conformance/errors/exits/preview.alu) attaches the row ID.
`exportRows` forwards it with `?` and `main` prints the rejected title to stderr.
[Change the row capacity](../../tests/conformance/errors/exits.py) and compare interpreter and native output.

| Row capacity | Arguments | Status | Stdout | Stderr |
| --- | --- | ---: | --- | --- |
| 6 or 7 bytes | `ok x` | 0 | `1,ok\n2,x\ndone\n` | `""` |
| 6 bytes | `ok abc long x` | 1 | `1,ok\n` | `abc\n` |
| 7 bytes | `ok abc long x` | 1 | `1,ok\n2,abc\n` | `long\n` |

Both failures skip `x` and leave earlier writes visible.
[Cleanup](ownership.md#deferred-cleanup) runs for both explicit errors and `?`. See the [allocation failure](../../tests/conformance/ownership/cleanup.py).

## Run the cases

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/errors/run.py
```

The [suite](../../tests/conformance/errors/run.py) requires [native tools](../../tests/conformance/README.md). Interpreter runs use an empty `PATH`.

## Coverage limits

These 64-bit host cases omit `attempt`, [raises and panics](../adr/0050-explicit-propagation.md), owning errors, stream failures, WASI and boards. They do not compare backends.

[Language reference](README.md) · [ADR 1205](../adr/1205-error-conformance.md)
