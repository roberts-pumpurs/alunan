# 0121. Select directory inputs by access mode and policy

Status: Accepted for the prototype

## Question

If I rename `input` in the file copier, can it read a different tree?
If the listener fails to start after three directory opens, who closes
the descriptors?

```sh
rg -n 'fn main|PathPolicy|openRead' tests/library/copy.alu
rg -n 'directory_key|native_command|release_root' src/adr_00{39,71}*
target/debug/alunan explain --host tests/library/launch-order.alu
```

Follow the directory type through any aliases to its policy declaration.
The report lists each input, the launch key and the passing mode.
The launcher's environment supplies the actual path. The earlier
[parameter convention](0085-directory-launch.md) let a local rename
select a different grant. It also hid a change of access mode behind
an unchanged parameter name.

## Decision

Apply the entry rule in [ADR 0072](0072-program-entry-points.md).
Select each native directory by access mode and the case-sensitive
name of its declared policy. Keep the [managed tree requirement](0120-managed-directories.md).
For the [copier](../../tests/library/copy.alu), migrate both keys.

| Type | Old key | New setting |
| --- | --- | --- |
| `&ReadDir<Config>` | `ALUNAN_DIR_input` | `ALUNAN_DIR_READ_Config=managed:/srv/config` |
| `&AppendDir<Logs>` | `ALUNAN_DIR_logs` | `ALUNAN_DIR_APPEND_Logs=managed:/srv/logs` |

There is no fallback to a parameter name. Changing a parameter name,
parameter order or import alias leaves the key unchanged. Changing
the policy name or access mode changes the key. An environment key
selects a directory. The resolved nominal type still determines the
path checks and effects.

The short name makes launch files independent of package layout.
Two declarations in different modules can have the same short name.
If two inputs would select the same key, reject the root in check,
build and run. Use distinct policy names for distinct roles.
To share one directory, borrow one input and pass it to both callers.
A read grant and an append grant for one policy use separate keys.
The standalone embedding interface keeps its caller-supplied tables.

## Cleanup

The [native adapter](../../src/adr_0039_native_backend/entry.rs)
opens directories in declaration order. It then prepares the host
services, including any listener. A failed acquisition skips main
and starts cleanup at the last successful acquisition. On a normal
return the adapter closes the listener first and releases the
directories in reverse order. A close failure leaves the remaining
releases in place. The adapter tracks cleanup failure separately
from application status until it chooses the process exit code.
A launch or cleanup failure maps to 2. That one code cannot identify
which close failed or distinguish a simultaneous application error.

Run `cargo test --locked --test packages launch_` and `sh tests/linux.sh`.
The [test command](../../tests/library/launch-order.alu) prints
`entered` and returns 23. The [test provider](../../tests/library/launch-order.c)
records each close. The trace is `21` when the third grant is absent
and `321` when the listener is absent. After entry the trace is
`L321`. Interrupting any one close preserves that trace and changes
the exit code to 2.
