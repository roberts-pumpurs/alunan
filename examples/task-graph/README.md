# Task dependencies

Add `task_graph = { path = "../task-graph" }` under `[dependencies]` in a
sibling package. The library uses core. The caller owns the source bytes
and one byte of mutable storage per task. The library starts no processes
and needs no host grants.

## Describe the graph

Pass `validate(data, &mut state, reference)` a slice whose length is the
number of declarations. Supply unique declaration names in source order.
The callback has this signature.

```alu
fn reference(data: Bytes, task: usize, slot: usize) -> Result<Span, Lookup>
```

Task indices start at zero. Slot zero names the task. Slots one and up
name its dependencies in order. Return `Ok(Span { start, end })` for the
bytes in `data[start..end]`. The range must be nonempty and in bounds.
Names compare byte for byte. A dependency can name a later declaration.

Return `Err(Lookup.End)` after the last dependency. Return
`Err(Lookup.Invalid(offset))` if the decoder fails. Validation reports
`GraphError.At(offset, problem)`. A missing name, repeated edge or cycle
points to a dependency. A malformed span reports `Problem.InvalidSpan`.
Discard the scratch state on error.

To inspect one dependency, call
`edge(data, count, task, slot, reference)` with a positive slot number.
It returns the declaration index or `count` at the end of the list.
It reports a graph error for a missing name or invalid range. Call
`validate` to check for duplicate edges and cycles across the graph.

## Drive one run

After validation succeeds, keep the same bytes, callback and state slice.
Only the scheduler should write the slice. One coordinator calls
`claim(data, &mut state, reference)` when it has capacity to start a job.
Handle any `GraphError` first. For `Ok(launch)`, use `match move launch`.
Only `Launch.Start(task)` binds a task index.

| `Launch` | Coordinator action |
| --- | --- |
| `Launch.Start(task)` | Start `task`. The scheduler has marked it running. |
| `Launch.Wait` | Wait for a running job to finish. |
| `Launch.Done` | Stop. No job can start and none is running. |

The first eligible declaration wins. Call
`finish(&mut state, task, Outcome.Succeeded)` only after success.
Use `Outcome.Failed` for a failed start or a failed job. A rejected
completion returns `false`. A failure blocks all downstream tasks.
Independent jobs can still start. Track failures in the coordinator
because `Done` alone does not imply success.

Call `cancel(&mut state)` to prevent further starts. Drain every running
job with `finish`. The coordinator owns process termination and cleanup.
Use a fresh validation for a new run.

## Check the caller

Run these commands with an absolute path to the Alunan compiler in `A`.

```sh
cd examples/task-graph
"$A" fmt --check
"$A" test --locked
"$A" build --locked
python3 -B verify.py "$A"
cd tests/caller
"$A" fmt --check
"$A" run --locked -- 'test build;build check;check' '>check' wait +check '>build' +build '>test' +test done
```

The [fixture](tests/caller/src/main.alu) separates declarations with
`;` and names with spaces. It lends up to 256 bytes of local storage.
Each argument after the graph asks for a launch, records a completion
or checks the scheduler state. Prefix a name with `>` to expect a start,
`+` to report success or `-` to report failure. Use `cancel`, `wait` and
`done` for cancellation and the two other launch decisions.

The [comparison](verify.py) checks both engines against Python's
`TopologicalSorter`. It enumerates every directed graph without self
edges on three tasks. It also checks a diamond, a self edge, malformed
input and invalid completions. See [ADR 0401](../../docs/adr/0401-task-graph.md)
for the storage and scheduling decisions.
