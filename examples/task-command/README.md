# Run one declared task

Add these dependencies to a sibling package.

```toml
[dependencies]
task_config = { path = "../task-config" }
task_command = { path = "../task-command" }
```

Call [`validate(data)`](../task-config/README.md#read-tasks-in-order)
once. Keep the same manifest bytes. Use byte offset `0` for the first
declaration and each `Task.next` for the next one. Stop at `data.len()`.
Pass the selected declaration's offset as `at`.

```alu
use std::process::{Spawn, ChildWait, SignalSend, ToolError, ToolOutput};
use task_command::{prepare, runPrepared};

fn runOne(data: Bytes, at: usize, out: &mut [u8], err: &mut [u8])
    -> Result<ToolOutput, ToolError> needs Spawn, ChildWait, SignalSend, Stall {
    let mut args = [0u8; 16384];
    let mut env = [0u8; 16384];
    let request = prepare(data, at, &mut args, &mut env)?;
    runPrepared(data, &request, &args[0..args.len()], &env[0..env.len()], &mut out, &mut err)
}
```

To check all commands before launch, call `prepare` for each declaration
without calling `runPrepared`. You can reuse the two buffers if you
prepare the selected task again before launch. To keep several requests,
give each its own storage. Discard the buffer contents on error.

A `Request` identifies the tool in `data[toolStart..toolEnd]` and the
encoded lists in `args[0..argBytes]` and `env[0..envBytes]`. Pass all
three buffers unchanged. Each list holds up to 64 entries. The combined
limit is 16,384 bytes, including two length bytes per entry. You can
supply smaller buffers. A short buffer or invalid request gives
`ToolError.Invalid`.

Run on the launch thread. Set the working directory and
[tool grants](../../docs/adr/0402-granted-tools.md#authority) in the
launcher. A nonzero child exit returns `Ok` with that `status`.
Check `outLen` and `errLen` against their buffer lengths before reading
the prefixes. Check `outTruncated` and `errTruncated` separately.
A missing tool grant gives `ToolError.Denied`.

## Verify the package

Set `A` to the absolute path of the Alunan compiler. Run these commands
from the repository root.

```sh
cd examples/task-command
"$A" check --locked
"$A" fmt --check
"$A" lint --locked
"$A" test --locked
python3 -B verify.py "$A"
```

The [native comparison](verify.py) uses the four commands in
[the task manifest](../task-config/tasks.toml). See
[ADR 0407](../../docs/adr/0407-task-command.md) for the boundary between
preparation and launch.
