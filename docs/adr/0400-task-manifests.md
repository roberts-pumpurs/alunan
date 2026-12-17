# 0400. Decode task manifests as byte ranges

## Question

How can `test` depend on `check` before the file declares `check`?
Does reading `tool = "alunan"` authorize a process?

```sh
rg -n 'tasks\.|deps|tool' examples/task-config/tasks.toml
rg -n 'fn (validate|task|item|inspect)|DuplicateTask|InvalidDependency|needs ' examples/task-config/{src,tests/caller/src}
```

Start at [inspect](../../examples/task-config/tests/caller/src/main.alu).
It validates the whole file before printing the first task. Follow
[task and checkItems](../../examples/task-config/src/tasks.alu) to
the dependency name check. The decoder accepts the name without
looking it up. It preserves unknown names, repeated dependencies and
cycles for the graph builder. The caller can collect all declarations
before resolving any edge.

## Decision

Use the [task file subset](../../examples/task-config/README.md#supported-toml)
and expose one `Task` at a time. Its fields point into the caller's
unchanged bytes. Task, dependency and tool names share the same bare
alphabet. Reject escapes so two source ranges can be compared byte
for byte. A missing array has no range. An explicit empty array
retains its brackets. A malformed array returns an error with a byte
offset.

The decoder uses core alone. Its signatures have no `needs` clauses.
The example caller reads stdin and writes the decoded tasks or an
error. A tool name identifies a grant that a runner must supply.
Reading the name cannot launch a process. A runner must pass arguments
as separate values and construct the environment from explicit entries.

## Tradeoffs

A map of task names would require storage and a separate way to retain
order. Instead, `validateTask` scans earlier statements for a matching
table name. For equal-sized tables, that takes quadratic time in the
task count. This choice suits small manifests. The caller reads the
tasks again after validation. It must keep the bytes unchanged because
an offset alone cannot identify its source.

To trace an array value, follow [item](../../examples/task-config/src/syntax.alu)
from the opening bracket through each comma. A search for the field
name alone finds the array range. The reader still has to follow
`next` to distinguish a final empty argument from the end of the list.
The [comparison](../../examples/task-config/README.md#verify-the-decoder)
checks that distinction in both engines.
