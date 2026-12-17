# Run build tasks

Run these commands in `examples/tasks` with Alunan on your path.
Check that `command -v alunan` prints an absolute path.
Only grant arguments for a manifest you trust.
The [tool grants](../../docs/adr/0402-granted-tools.md#authority) let
the manifest pass arbitrary options to that compiler.

```sh
A=$(command -v alunan)
mkdir -p target
"$A" build --locked --bin run -o target/run
(
    cd ../task-config || exit 2
    ALUNAN_TOOLS=1 ALUNAN_TOOL_alunan="$A" ALUNAN_ARGV_alunan=all \
        ../tasks/target/run < tasks.toml
)
```

The runner reads the [manifest](../task-config/tasks.toml) on stdin.
The runner and the preview accept up to 16,384 bytes and 256 tasks.
Each child runs in the directory you chose when you started the runner.
Here, `check --locked`, `fmt --check`, `lint --locked` and `test --locked`
run against `task-config`. Expect the package test report and exit 0.
The children receive an empty environment. To pass entries, list them
in `env` and grant `ALUNAN_ENV_alunan=all`.

The runner checks the graph and every command before the first launch.
A failed prerequisite blocks its dependents. Independent tasks still
run. The runner returns the first nonzero child status unless a runner
error or cancellation stops the run.

| Condition | Result |
| --- | --- |
| Invalid manifest, dependency graph or command request | Exit 1 before any launch. |
| Missing `ALUNAN_TOOLS=1` | The host exits 2 before `main` without a diagnostic. |
| Missing tool, argument or environment grant | Exit 2 with `tool grant denied` at launch. |
| Granted executable fails to start | Exit 2 with `cannot start tool`. |
| Manifest exceeds either limit or an I/O operation fails | Exit 2. |
| Runner observes cancellation | Exit 130. No queued task starts. |

After each child exits, the serial runner forwards up to 16,384 bytes each
to stdout and stderr. It reports `stdout truncated` or `stderr truncated`
on stderr for each stream that lost bytes. Truncation leaves the exit
status unchanged. See [ADR 0411](../../docs/adr/0411-task-execution.md)
for scheduling and cancellation.

## Run two independent tasks together

Use `parallel` when tasks without a dependency between them can safely
share the working directory. Declare a dependency if one task needs
another task's output.

```sh
A=$(command -v alunan)
mkdir -p target
"$A" build --locked --bin parallel -o target/parallel
(
    cd ../task-config || exit 2
    ALUNAN_TOOLS=1 ALUNAN_PARALLEL_TOOLS=1 \
        ALUNAN_TOOL_alunan="$A" ALUNAN_ARGV_alunan=all \
        ../tasks/target/parallel < tasks.toml
)
```

The host requires `ALUNAN_PARALLEL_TOOLS=1` even when only one task
is ready. The serial `run` command needs no parallel grant.

Here, `check` and `format` run together. The runner waits for both,
then runs `lint` alone. It starts `test` only if all three succeeded.
If both jobs fail, the runner returns the status of `check` even when
`format` finished first. Each job has the same capture limits as in
`run`. The runner forwards each stream in the order it claimed the
jobs. [ADR 0412](../../docs/adr/0412-parallel-tasks.md) explains how
the graph determines that order.

## Reuse successful results

Run the [cached build](CACHED.md) to skip work when the tool, declared
inputs, prerequisite keys and output contents still match. This command
runs one job at a time. An empty input list forces the job to run.

## Preview the order

Preview the order without granting access to any tools.

```sh
alunan explain --host --locked --bin tasks
alunan run --locked --bin tasks < ../task-config/tasks.toml
```

The [example manifest](../task-config/tasks.toml) produces this plan.

```text
check
format
lint
test
```

The [preview](src/main.alu) reads the [manifest](../task-config/README.md)
on stdin and passes its allocator to the [indexed planner](../task-index/README.md).
The planner resolves forward references and computes the whole order
before printing the first name. It picks the first ready task in declaration
order after each assumed success. The command needs allocation, release
and the three standard streams. It never starts a tool.

Exit status 0 means the plan is complete. For invalid input, the command
exits 1, leaves stdout empty and reports a zero-based byte offset on stderr.
Allocation failure leaves stdout empty and reports `out of memory` with
status 2. I/O errors, capacity limits and an invalid index also give
status 2. A write failure can leave a partial plan.

## Use the planner in another caller

Use [`task_index::plan`](../task-index/README.md#use-the-planner) for the
same preview as `tasks`. For a caller without an allocator, see
[`compare`](src/bin/compare.alu). It calls [`tasks::plan`](src/lib.alu)
with one byte of state per task and rescans the manifest to resolve names.
Both callbacks receive the zero-based position and the task name.
Return `false` to stop with `PlanFailure.Output`.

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

## Verify the commands

Use Python 3.11 or later to verify the preview and runners.

```sh
alunan check --locked
alunan lint --locked
alunan test --locked
alunan fmt --check
alunan build --locked
python3 -B verify.py "$(command -v alunan)"
python3 -B ../task-index/verify.py "$(command -v alunan)"
python3 -B verify_run.py "$(command -v alunan)"
python3 -B verify_parallel.py "$(command -v alunan)"
python3 -B verify_cached.py "$(command -v alunan)"
```

The [verifier](verify.py) uses Python's `tomllib` and `TopologicalSorter`
to compute the expected order. The [interpreter caller](src/bin/compare.alu)
compares each name with an argument. The verifier checks the native
command's stdout, stderr and exit status.

The [runner comparison](verify_run.py) checks the package build against
direct execution. It also checks launch order, failed prerequisites,
invalid requests, grants, capture limits and cleanup after interruption.

The [parallel comparison](verify_parallel.py) requires two live children
to open opposite ends of a named pipe. It checks both completion orders
and interrupts the runner with two jobs active and a third queued.
