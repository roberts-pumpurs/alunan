# 0412. Run two ready tasks together

## Question

If `format` fails before `check` finishes, can `lint` start immediately?
Which status does the build return if `check` also fails?

```sh
rg -n 'tasks\.|deps' examples/task-config/tasks.toml
rg -n 'fn (ready|claim|finish|cancel)|state\[dep\]' examples/task-graph/src/schedule.alu
rg -n 'execute\(|runBatch|runOne|runToolPair|runPrepared' examples/tasks/src
rg -n 'claim\(|Launch\.|finish\(|firstFailure' examples/tasks/src
rg -n 'Spawn_capturePair|prepare_tool|capture_tools|supervise' src/adr_0071_host_environments/child.c
```

In the [package manifest](../../examples/task-config/tasks.toml),
`test` comes first but needs three successful checks. Follow
[`claim`](../../examples/task-graph/src/schedule.alu) through its scan
in declaration order. It marks `check` running. The next scan skips
`check` and claims `format`. Both calls happen before either child starts.

The [parallel runner](../../examples/tasks/src/bin/parallel.alu)
waits for both results before it can claim `lint`. It keeps the first
nonzero status in claim order, so the status of `check` wins. A failure
leaves `test` blocked. Once `lint` finishes, the scheduler returns
`Done` because no task can start and none is running.

## Decision

Keep one owner of the [graph state](0401-task-graph.md) on the launch
thread. A second `Start` selects [`runToolPair`](0406-tool-pair.md).
A second claim that returns `Wait` means only the first job can run.
Use the [serial launch](0407-task-command.md) for that job.

To find the launch code, follow the callback each binary passes to
[`execute`](../../examples/tasks/src/lib.alu). The serial runner passes
`runOne`. The parallel runner passes `runBatch`. Only `parallel` can reach
`runToolPair`. The host checks for
`ALUNAN_PARALLEL_TOOLS=1` before reading the manifest. Separate binaries
keep [serial execution](0411-task-execution.md) and the
[preview](0415-task-index.md) independent of the parallel launch grant.

Both runners check every request before the first launch. The provider
checks grants for both jobs before it starts either one. If the OS
rejects the second launch, the first job may already have changed files.
The provider stops and reaps any live direct child and returns one error
for the pair. The runner discards partial output and stops scheduling.
On cancellation it cancels pending tasks and returns 130.

## Tradeoffs

The pair holds four capture buffers of 16,384 bytes each. The provider
drains all four pipes and returns the two results in argument order.
Follow each result back to its claim to identify its task. The output
does not reveal which child finished first.

A free slot stays idle until its sibling finishes. A task that becomes
ready after the first success can change the order between commands.
Suppose the manifest lists `package`, `compile` and `lint` in that order.
Only `package` depends on `compile`. After `compile` succeeds, the serial
runner picks `package` next. The parallel runner has already claimed
`lint` alongside `compile`. If `lint` exits 255 and `package` exits 254,
the parallel runner returns 255 and the serial runner returns 254.

In the [native comparison](../../examples/tasks/verify_parallel.py),
the [children](../../examples/tasks/run_probe.py) open opposite ends of
a FIFO. The reader waits for the writer to exit. The verifier swaps
their declaration order and checks that the first declaration in the
pair always supplies the first output and the exit status.
