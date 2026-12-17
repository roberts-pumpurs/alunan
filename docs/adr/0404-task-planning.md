# 0404. Validate the whole manifest before printing a plan

The [`tasks` command](0415-task-index.md) now indexes the manifest.
This decision describes the callback planner used by
[`compare`](../../examples/tasks/src/bin/compare.alu). The runners
still use its `prepare` and `reference` helpers.

## Question

Why does `test` appear last when the manifest declares it first?
If `lint` depends on a missing task, can the planner still print `check`?

```sh
rg -n 'tasks\.|deps' examples/task-config/tasks.toml
rg -n 'plan|prepare|taskAt|reference|claim|finish|Launch\.' examples/tasks/src
rg -n 'fn (validate|task|item|edge|claim|finish)|state\[dep\]' examples/{task-config,task-graph}/src
```

The [manifest](../../examples/task-config/tasks.toml) gives `test` three
prerequisites. Follow [prepare](../../examples/tasks/src/lib.alu) through
both calls to `validate`. The [decoder](../../examples/task-config/src/tasks.alu)
checks the entire file and returns the declaration count. The
[graph](../../examples/task-graph/src/graph.alu) checks the dependencies
of every declaration before `plan` can claim a task. A missing dependency
anywhere leaves stdout empty.

## Decision

The caller keeps the original bytes and supplies one byte of scheduler
state per declaration. The return type of `prepare` tells the compiler
that the task count fits the state slice. Validation, claims and
completions use exactly that prefix. Spare bytes cannot create extra
tasks.

The graph asks `reference` for a declaration by its zero-based index.
Slot zero returns the task name. Slot one returns the first dependency.
For example, task zero, slot three points to `lint` in the `deps` array.
Follow `taskAt` through each `Task.next`, then follow
[item](../../examples/task-config/src/syntax.alu) through the array.
The adapter passes the original byte offsets to the graph. A repeated
edge points to the second use of the name. Only the end of the list
returns `Lookup.End`.

The [scheduler](../../examples/task-graph/src/schedule.alu) scans in
declaration order on each claim. The planner passes the selected name
to the callback and records success as soon as the callback accepts
it. After `check`, `format` and `lint`
succeed, the next scan can select `test`. A caller that runs tools can
use the same declaration index to read the tool, arguments and
environment. It must report the actual outcome to `finish`.

## Tradeoffs

Resolving a name can require several scans of the same tables. An index
would save those scans at the cost of more caller storage. With the
callback, a reader must follow both the graph's slot number and the
decoder's scan to find the source range. Keeping the original ranges
lets diagnostics count bytes directly, even after a UTF-8 comment or
a CRLF line ending.

The [comparison caller](../../examples/tasks/src/bin/compare.alu) checks
each name against an argument without requesting stdout. The
[verifier](../../examples/tasks/verify.py) checks this loop in the
interpreter and the indexed native command against the same serial plans.
It cannot predict completion order when jobs run in parallel.
