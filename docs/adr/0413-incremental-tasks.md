# 0413. Reuse a task after verifying its inputs and outputs

## Question

Why does deleting `generated` rerun only `generate`, while changing the
generator script also reruns `bundle` even if it writes the same bytes?

```sh
rg -n 'tasks\.|deps|inputs|outputs' examples/tasks/cached/tasks.toml
rg -n 'claim|taskKey|reusable|invalidate|runPrepared|projectPaths|outputDigest|publishSuccess|keySlot|finish' examples/tasks/src/bin/cached.alu
rg -n 'toolDigest|addInputs|edge|addDependency' examples/tasks/src/bin/cached_key
rg -n 'ready|Succeeded' examples/task-graph/src/schedule.alu
rg -n 'removed output|changed tool|revert after' examples/tasks/verify_cached.py
```

The [manifest](../../examples/tasks/cached/tasks.toml) lists `bundle`
first. Follow `ready` in the [scheduler](../../examples/task-graph/src/schedule.alu)
to see why it waits for `generate`. Restoring a deleted output reproduces
the original input to `bundle`. The generator's key stays the same.
Changing the script changes the [key](../../examples/tasks/src/bin/cached_key/mod.alu)
that `addDependency` includes in the key for `bundle`.

## Decision

Keep cache and process grants out of the [preview](0415-task-index.md). The
[cached runner](../../examples/tasks/src/bin/cached.alu) checks the graph,
all command requests and path syntax before launch. It observes a task's
inputs and executable only after claiming the task. A table holds one
32-byte key per declaration. Only a hit or a successful, verified command
supplies a key to later claims. Follow `edge` to map each dependency
name to its table slot. The order of `deps` determines the hash order.

Require at least one declared input for reuse. Three commands in the
[serial example](../../examples/task-config/tasks.toml) read package files
without listing them. The runner cannot infer those reads. An empty set
of outputs is valid for a check that produces no files.

A missing output forces a run. The [path lookup](../../examples/task-inputs/src/inputs.alu)
distinguishes absence from invalid paths in input mode. The runner
requires the file tag for each present output. If all are present, hash
their current contents. Only `Ok(true)` from the [cache](0410-task-cache.md)
permits a skip. A failed read stops the run.

Invalidate the previous success before calling `runPrepared`. A denied
launch, failed child or interruption leaves no reusable record for that
attempt. Refresh the project listing after each child, since even a
failed command can change files. After exit zero, verify all outputs
again before publishing success. Report a failed publication to the caller.

## Tradeoffs

A hit saves a launch but still reads the executable, declared inputs
and outputs. Rebuilding the listing after a launch costs a walk of the
whole project. This lets a later claim see new files without predicting
which paths a command creates.

A digest cannot identify undeclared reads. To audit a hit, follow the
[launcher](../../examples/tasks/CACHED.md) to check the working directory,
tool paths and cache grants, then inspect the command's reads. The
[observation contract](0409-task-inputs.md) assumes stable files and
matching grants. The runner cannot enforce those conditions across
independent host grants.
