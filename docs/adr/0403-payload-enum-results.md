# 0403. Return a payload enum in Ok

## Question

Can a coordinator read a task index when the scheduler says to wait?

```sh
rg -n 'enum Launch|fn claim|Launch\.|match move launch' examples/task-graph/{src,tests/caller/src}
rg -n 'claim\(|Launch\.' examples/tasks/src
rg -n 'enum Launch|Launch\.Start|match move|let Ok' tests/payload_enum.rs
```

The [scheduler](../../examples/task-graph/src/schedule.alu) returns
`Result<Launch, GraphError>`. In the
[coordinator](../../examples/task-graph/tests/caller/src/main.alu),
follow `step` to see how `Launch.Start(task)` supplies the index for
the name check. The `Wait` and `Done` arms have no index to read.

The [parallel runner](../../examples/tasks/src/bin/parallel.alu) makes
a second claim while the first task is running. Follow `runBatch` to
see why `Wait` runs the first task alone. For a second `Start`, the
runner still checks that the index fits the state slice.

## Decision

Allow a declared enum as the success type of `Result` when each variant
has at most one scalar field. [ADR 0511](0511-record-payloads.md) extends
this rule to a plain record. In the [imported example](../../tests/payload_enum.rs),
follow `relay` to see which errors it maps. The caller handles failure with
`let Ok(next) = relay(move result) else { return 9; };`. Then
`match move next` consumes the decision. The compiler checks both
matches for coverage. A caller can inspect the decision with
`match &next` and move it later.

The outer result distinguishes success from failure. On success the
native backend uses the existing variant and value fields. A zero
variant field means the value identifies a fieldless variant. For
`Start`, the variant field holds its one-based position and the value
holds the index. This keeps `Start(0)` distinct from `Wait`. The
interpreter saves the enum inside a successful result.

## Implementation and limits

```sh
rg -n 'ResultShape::Payload|Self::Payload' src
rg -n 'fn (result_cases|bind_pattern|error_field|success_fields|success_payload)|NestedSuccess' src
```

The compiler uses the same constructors and coverage checks on both
sides of `Result`. A reader tracing a successful value must therefore
follow `Ty::Error` after the outer match. The checker records which
bindings came from `Ok` so that move diagnostics can name the enum.
It discards that information before execution.

Fieldless enums keep their copy rules. A variant with an owner, a
nested error, a scalar union or two fields cannot appear in a success
enum. [Machine export](0416-task-eligibility.md) supports `Launch` with
one `usize` payload. Other success layouts can still fail at the result
type in the source.
