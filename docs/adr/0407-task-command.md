# 0407. Prepare a declared command before launch

## Question

Which executable runs `test --locked`? Can the caller reject a duplicate
environment name in a later task before the first child starts?

```sh
rg -n 'tasks\.test|tool|args|env' examples/task-config/tasks.toml
rg -n 'prepare|checkName|appendToolEntry|runPrepared|runTool' examples/task-command/{src,tests/caller/src}
rg -n 'ALUNAN_TOOL|ALUNAN_ARGV|ALUNAN_ENV' examples/task-command/verify.py
rg -n 'tool_grant|tool_entries|Spawn_capture' src/adr_0071_host_environments/child.c
```

The [declaration](../../examples/task-config/tasks.toml) names `alunan`.
Follow the [launcher](../../examples/task-command/verify.py) to find the
absolute path it grants and the directory it selects. The manifest alone
cannot tell you which compiler runs. The launcher can change the compiler
without editing the task.

## Decision

The caller [validates the manifest](0400-task-manifests.md) once and
chooses declaration offsets. [Preparation](../../examples/task-command/src/lib.alu)
takes one offset and the original bytes. It needs no process grants.
A planner can prepare every command before it starts any of them.
Dependency order and eligibility stay with the caller.

Preserve each argument as one length-prefixed entry. An empty argument
occupies two bytes. An absent environment supplies zero bytes. Compare
environment names byte for byte up to the first `=`. Reject a repeated
name even when the values differ. Check the
[provider limits](0402-granted-tools.md#arguments-and-environment)
during preparation so the planner can report an oversized command
before launch.

Only `runPrepared` calls `runTool`. The provider checks the supplied
bytes again because any caller can construct them. It resolves the exact
tool identifier and checks the argument and environment grants at launch.
Preparation cannot predict a denied grant or a failed start. The caller
gets the provider's [output](0402-granted-tools.md#output) or
[error](0402-granted-tools.md#errors) unchanged.

## Tradeoffs

The [request](../../examples/task-command/README.md) stores two byte
offsets and two lengths. It needs no allocator. The compiler cannot tie
those numbers to the manifest and buffers that produced them. A bounds
check catches a short buffer but cannot detect a different command of
the same length. Keep the bytes unchanged or prepare the command again
when its turn comes. Reusing the buffers this way costs a second pass
over the declaration.

`checkName` scans earlier environment entries for each new name.
This avoids a separate name table. The 64-entry limit bounds a valid
request to 2,016 name comparisons.

## Evidence

The [preparation tests](../../examples/task-command/tests/prepare.alu)
check the encoded bytes and both sides of each size limit. The
[native caller](../../examples/task-command/tests/caller/src/main.alu)
runs the tasks in the order the verifier supplies. The verifier compares
both streams and the exit status with direct commands. It repeats each
command without the argument grant. A [probe](../../examples/task-command/tests/caller/probe.c)
reports its arguments and environment and overfills one stream at a time.
