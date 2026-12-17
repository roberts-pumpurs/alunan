# 0511. Return a record or the end of input

## Question

Can a caller mistake the end of a JSON array for a closed issue with
ID zero and an empty title?

```sh
rg -n 'struct Step|enum Step|fn nextIssue|done: true|issue\.done|Step\.End' examples/document-records/src
rg -n 'struct Issue|enum Step|Step\.(Record|End)' tests/programs/issue-step.alu
```

The original [decoder](../../examples/document-records/src/json.alu)
returned all three values at the end of the array. Each value is also
valid in an issue. The [exporter](../../examples/document-records/src/export.alu)
had to check `issue.done` before reading the other fields.

## Decision

Extend [ADR 0403](0403-payload-enum-results.md) to allow a plain record
as the only field of a variant in a successful result.

```alu
struct Issue { id: usize, titleLen: usize, open: Bool, next: usize }
enum Step { Record(Issue), End }
```

In the [JSON decoder](../../examples/document-records/src/json.alu) and
the [minimal example](../../tests/programs/issue-step.alu), `nextIssue`
returns `Result<Step, DecodeError>`. The caller handles the error first.
Then `match move step` binds an `Issue` only in the `Step.Record` arm.
The `Step.End` arm has no next offset or issue fields.

A named record enters the variant with `Ok(Step.Record(move issue))`.
The declaration fixes the record type. A different struct with the same
fields fails at the constructor. A shared match lets a caller read the
fields and later consume the enum. It cannot transfer the record.

## Tradeoffs

A reader must follow two matches to find the next offset. The first
distinguishes a decode error from success. The second distinguishes a
record from the end of input. The title stays in caller storage, so
the reader must still follow `titleLen` to the slice of that buffer.

```sh
rg -n 'Field::Record|fn check_success_enum|fn bind_pattern' src
rg -n 'ScalarError|UnwrapError|RecordVariant|RecordEnums' src/adr_003{6,9}*
rg -n 'payload_enum' tests/{incremental,lean}.rs
```

Follow `Op::ScalarError` for both scalar and record constructors.
`Field::Record` identifies the declared type at construction and when
`Op::UnwrapError` binds it. The interpreter keeps the record with its
variant. Native code generates a union for each enum that carries
records. The union has a typed member for each record type.
Every value of that enum reserves space for the largest
payload, even `End`. Scalar enums keep their existing layout.

The checker rejects records that own resources or borrow storage.
An enum with a record payload cannot be a result's error type or a
nested error. Widening an error set would also have to preserve the
record across different native layouts.
Lean export stops at the unsupported result type and names the source
location.
