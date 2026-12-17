# 0401. Claim a task only after its prerequisites succeed

## Question

Can `verify` start after `build` succeeds but before `test` finishes?
What if the coordinator cancels while both jobs run?

```sh
rg -n 'diamond|verify|sorter.done|cancel' examples/task-graph/verify.py
rg -n 'fn (reference|validate|edge|claim|finish|cancel)|LaunchKind|Outcome' examples/task-graph/{src,tests/caller/src}
```

The [diamond](../../examples/task-graph/verify.py) declares `verify`
first. Follow [reference](../../examples/task-graph/tests/caller/src/main.alu)
to see how slots one and two identify `build` and `test`. Follow
[edge](../../examples/task-graph/src/graph.alu) to resolve each name
to a declaration index. The [scheduler](../../examples/task-graph/src/schedule.alu)
requires success at both indices before it can claim `verify`.

## Decision

Use declaration order to break ties. One coordinator owns the run.
A claim marks the selected task running before it returns the index.
Only a running task can finish. A failure leaves every dependent
ineligible. The coordinator can still claim unrelated work.

Cancellation retires all pending tasks, including tasks that have yet
to satisfy a prerequisite. Running tasks can finish in either order.
Their completions cannot make a cancelled task eligible. The coordinator
must serialize claims with cancellation and account for each claimed
job, even when the process fails to start.

## Storage and diagnostics

The decoder supplies unique names and a task count. The caller passes
the original bytes and a callback that returns half-open name spans.
The callback distinguishes the end of a dependency list from an error.
This lets the graph report an invalid range at byte zero. It also lets a
diagnostic point to the repeated use of a name instead of its declaration.

Validation first marks each dependency in a single declaration to detect
duplicates. Then `finishOneTask` follows the first unfinished dependency
until it finds a task with no unfinished dependencies or revisits the
current path. A revisit identifies the edge that closes a cycle, even
when the walk starts outside the cycle. Each successful walk finishes
one task. The next walk retraces the path instead of storing a stack.
Only a successful validation resets every marker to pending.

A mutable slice of edge records would let the graph store resolved indices.
The compiler accepts mutable byte slices and rejects `&mut [State]`.
Use one marker per task and resolve names on demand. This costs repeated
source scans. To trace a decision, a reader must follow the callback
and the declaration order. The graph needs no allocator, fixed task
limit or copy of the decoder. The compiler cannot tie a callback and
a byte slice to an earlier validation. The caller must keep both stable
and leave the state to the scheduler throughout a run.

The [package checks](../../examples/task-graph/README.md#check-the-caller)
compare finite schedules in the interpreter and native code. They cover
the coordinator's decisions. Process launch, termination and output
collection belong to the runner.
