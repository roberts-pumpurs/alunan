# Plan build tasks

Run the planner in `examples/tasks` with Alunan on your path.

```sh
alunan run --locked --bin tasks < ../task-config/tasks.toml
```

The [example manifest](../task-config/tasks.toml) produces this plan.

```text
check
format
lint
test
```

The planner reads the [task manifest format](../task-config/README.md)
on stdin. It checks the entire manifest and dependency graph before
printing the first name. It assumes each task succeeds before it picks
the next one. It never invokes a tool.

The command accepts up to 16,384 bytes and 256 tasks. Exit status 0
means the plan is complete. For invalid input, the command exits 1,
leaves stdout empty and reports a zero-based byte offset on stderr.
An I/O error, a capacity limit or an unexpected scheduler result
gives status 2. A write failure can leave a partial plan.

## Use the planner in another caller

For a serial preview, call [plan](src/lib.alu) with the original bytes,
a mutable byte slice and a callback. The callback receives the zero-based
position in the plan and the task name. Return `false` to stop with
`PlanFailure.Output`.

To control task completion yourself, use the lower-level functions.

1. Call [prepare](src/lib.alu) with the manifest bytes and a mutable
   byte slice. Reserve at least one byte per task. Success returns
   the task count. Discard the state on error.
2. Pass the same input, the first `count` bytes of state and the
   `reference` callback to [claim](../task-graph/README.md#drive-one-run).
3. For `LaunchKind.Start`, call `taskAt(data, launch.task)` to read the
   declaration. Its fields refer to the original manifest. Report the
   outcome with `finish` before claiming the next task in a serial run.

[ADR 0404](../../docs/adr/0404-task-planning.md) explains how the
planner resolves forward references and reports byte offsets.

## Verify the plan

Use Python 3.11 or later for the comparison.

```sh
alunan check --locked
alunan lint --locked
alunan test --locked
alunan fmt --check
alunan build --locked
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) uses Python's `tomllib` and `TopologicalSorter`
to compute the expected order. The [interpreter caller](src/bin/compare.alu)
compares each name with an argument. The verifier checks the native
command's stdout, stderr and exit status.
