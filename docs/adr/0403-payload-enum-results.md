# 0403. Return a payload enum in Ok

## Question

Can a coordinator read a task index when the scheduler says to wait?

```sh
rg -n 'LaunchKind|launch\.task|fn claim' examples/task-graph/{src,tests/caller/src}
rg -n 'enum Launch|Launch\.Start|match move|let Ok' tests/payload_enum.rs
```

The [scheduler](../../examples/task-graph/src/schedule.alu) returns
`state.len()` as the task index for both `Wait` and `Done`. A reader
must check each use of `launch.task` against `launch.kind` in the
[coordinator](../../examples/task-graph/tests/caller/src/main.alu).
The [imported example](../../tests/payload_enum.rs) declares
`enum Launch { Start(usize), Wait, Done }`. Follow `relay` to see which
errors it maps. In `code`, only `Launch.Start(index)` binds an index.

## Decision

Allow a declared enum as the success type of `Result` when each variant
has at most one scalar field. The caller handles failure with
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
enum. Lean export reports the unsupported result type at its source.
