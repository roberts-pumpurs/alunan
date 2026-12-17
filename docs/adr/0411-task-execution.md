# 0411. Run the package build from the validated task graph

## Question

If `fmt --check` fails, why does `lint` still run? What keeps `test`
from starting even though the manifest lists it first?

```sh
rg -n 'tasks\.|deps' examples/task-config/tasks.toml
rg -n 'execute|runOne|prepare|reference|claim|launch\.task|runPrepared|finish|cancel|exitStatus' examples/tasks/src/{bin/run,lib}.alu
rg -n 'fn (ready|claim|finish|cancel)|state\[dep\]' examples/task-graph/src/schedule.alu
rg -n 'prepare|checkName|runPrepared|runTool' examples/task-command/src/lib.alu
rg -n 'Spawn_capture|tool_grant|stopping|wait_child' src/adr_0071_host_environments/child.c
```

In the [manifest](../../examples/task-config/tasks.toml), only `test`
depends on `format`. The [runner](../../examples/tasks/src/bin/run.alu)
passes `runOne` to [`execute`](../../examples/tasks/src/lib.alu). Follow
the child status through `complete` to `finish`. The
[scheduler](../../examples/task-graph/src/schedule.alu) checks for
success at every dependency in `ready`. After a failed format check,
`claim` can still select `lint`. It returns `Done` once no task can
start and none is running. The runner keeps the first nonzero status
because `Done` also ends a successful build.

## Decision

Keep the [preview](0404-task-planning.md) separate. It records success
after printing a name and needs no tool grants. The runner uses the same
manifest and graph checks, then [prepares](0407-task-command.md) every
request. A duplicate environment name in the last task prevents even
the first launch. A missing grant can still stop the run partway through.
Follow the [launcher](../../examples/tasks/README.md) to find the working
directory, executable and grants.

The runner records each declaration's byte offset during preparation.
Two bytes per offset cover the 16,384-byte manifest limit. The runner
uses `launch.task` to look up that offset. For this build the first
launch selects declaration 1, `check`. Declaration 0, `test`, runs last
if all three prerequisites succeed. Using the position in the preview
as a declaration index would run the tests before the checks.

The launch thread runs one command at a time and reports its outcome
before the next claim. On cancellation, `cancel` prevents pending tasks
from starting. The [provider](0402-granted-tools.md#supervision) checks
for shutdown before spawn and while it drains both pipes. It handles
termination and reaping of the direct child.

## Tradeoffs

The runner prepares each selected request a second time. Reusing the
argument and environment buffers keeps their size independent of the
task count. To trace the arguments of a launch, follow its index through
the saved offset to the original declaration.

The host returns a `usize` status. The command must return an `Int`.
[`exitStatus`](0414-checked-int-conversion.md) checks the range 0 through
255 and calls `toInt`. A child that exits 127 keeps that status.
A failed launch reaches `ChildError.Start` and the runner exits 2.

Bounded capture keeps the first 16,384 bytes of each stream per task.
The host drains the rest so a full pipe cannot stall the child. The
runner forwards only the reported prefixes after the child exits.
This loses the timing and relative order of writes across streams.
The two truncation flags tell the caller which streams lost bytes.

The [native comparison](../../examples/tasks/verify_run.py) checks the
[package build](../../examples/tasks/README.md#verify-the-commands)
against direct commands. It also checks which children actually start
after a failure or an interrupt.
