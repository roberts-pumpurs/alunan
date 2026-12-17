# 0402. Run a granted tool and capture both streams

## Question

Can a call to `probe` choose a different executable, pass a space
inside one argument or fill stderr while the parent waits for stdout?

```sh
rg -n 'runTool|outLen|errLen' tests/library/tool.alu
rg -n 'RunTool|ToolOutput|AppendToolEntry' src/adr_0071_host_environments/child.alu
rg -n 'RUN_TOOL|Spawn_capture' src/adr_0071_host_environments/mod.rs
rg -n 'ALUNAN_|Spawn_capture|wait_child|poll\(' src/adr_0071_host_environments/child.c
target/debug/alunan explain --host tests/library/tool.alu
```

The [caller](../../tests/library/tool.alu) names the tool, supplies the
arguments and chooses how many bytes to keep. Follow the launcher to
find the path and the grants. Searching for the path in the task source
will miss that decision. The launcher can move a tool without changing
the manifest.

## Authority

[runChild](0173-supervised-child.md) keeps its original contract.
`ALUNAN_SPAWN` grants no arguments, environment entries or capture.
Both launch helpers require `Spawn`, `ChildWait`, `SignalSend` and `Stall` on
the launch thread. Only the helpers can call the provider operations.

A reachable `runTool` requires `ALUNAN_TOOLS=1` at entry. The provider
looks up each tool by its exact identifier at the call. For example,
the launcher's grants for `probe` are independent.

| Grant | Authority |
| --- | --- |
| `ALUNAN_TOOL_probe=/opt/bin/probe` | Run this absolute path with stdin on `/dev/null` and capture stdout and stderr. |
| `ALUNAN_ARGV_probe=all` | Supply arbitrary arguments after the executable path. |
| `ALUNAN_ENV_probe=all` | Supply arbitrary environment entries. |

Without the last two grants only empty lists are legal. The provider
never searches `PATH`, invokes a shell or copies the parent environment.
Treat both extra grants as dangerous. Options can select code to run.
Environment entries can change the loader or the tools a child finds.
Grant them only when the launcher trusts the input as well as the
executable. The launcher controls the path and working directory for
the duration of the grant. The child runs with the launcher's OS
credentials. The grants provide no sandbox.

## Arguments and environment

`std::process::runTool(tool, args, env, &mut out, &mut err)` takes three
byte views and two disjoint output buffers. Build `args` and `env` in
separate buffers. Start each at zero bytes used. Call
`appendToolEntry(&mut buffer, used, entry)` with one byte view and
use the returned count for the next call. Pass `&buffer[0..used]`
to `runTool`. The helper needs no permissions. A NUL byte or insufficient
space gives `ToolError.Invalid` and leaves the buffer unchanged.

A tool identifier has 1 to 64 ASCII letters, digits, underscores or
hyphens. This keeps the lookup key in a fixed buffer and excludes
path components. Each argument or environment entry has a two-byte
little-endian length followed by exactly that many bytes. An empty
argument occupies two bytes. An empty list occupies none. Lengths
preserve spaces and let the provider reject embedded NUL bytes before
it constructs C strings.

Each environment entry has the form `NAME=value`. Names match the
ASCII pattern `[A-Za-z_][A-Za-z0-9_]*` and must be unique. Values can
be empty or contain more equals signs.

Each list holds up to 64 entries. Together they occupy up to 16,384
bytes including lengths. These limits bound the pointer tables and
string copies on the launch thread without a heap allocation. They
are provider limits. The OS can still reject the launch. The provider
checks the complete lists before opening either pipe. A caller can
construct a byte view without using the helper.

## Output

`ToolOutput` reports `status`, `outLen`, `errLen`, `outTruncated`
and `errTruncated`. Each length counts bytes kept in its own buffer.
A full buffer alone does not mean truncation. The provider sets that
flag when it discards a byte. It keeps draining both pipes after either
buffer fills. The caller can set either capacity to zero. Check each
count against its buffer length before slicing. Only a successful
result supplies counts. The buffers may contain partial writes on error.

## Errors

`runTool` returns `Result<ToolOutput, ToolError>`. Adding cases to
`ChildError` would break [exhaustive matches](../../tests/library/child.alu)
in existing programs. `ToolError.Child` carries that enum unchanged.
Match `ChildError.Start` to distinguish a failed launch from exit 127.
`ToolError.Denied` reports a missing grant. `ToolError.Invalid` reports
bad input. `ToolError.Capture` carries an OS error.

## Supervision

Keep the default SIGCHLD disposition, disable automatic reaping and
leave SIGINT and SIGTERM unblocked. Only the provider may reap the
direct child. It polls both pipes for up to 10 ms and reads at most
8,192 bytes from each ready pipe per pass. This bounds the work before
the next shutdown check even if one pipe stays readable.

On shutdown the provider requests SIGKILL once for a live child and
waits for its terminal status. A failed kill can leave the wait blocked.
If a normal exit wins the race, the provider drains buffered bytes
from closed pipes. There is no timeout or process group supervision.
Grant tools that leave no descendants holding pipe writers. Another
writer can prevent EOF and stall a normal call indefinitely.

## Evidence

Run `cargo test --locked --test packages supervised_child` on macOS.
`sh tests/linux.sh` runs the [caller](../../tests/library/tool.alu)
and the [fault tests](../../tests/library/tool-provider.c) on arm64
and x86-64 Linux. The [probe](../../tests/library/tool-probe.c)
alternates 4,096-byte writes until both streams reach 2 MiB. It writes
one extra byte to stderr. Only stderr should report truncation with
two 2 MiB buffers. Repeat with capacities of two bytes and one byte.

The fault tests count terminal waits and compare open descriptors
before and after each call. They interrupt reads, interrupt a busy
child with SIGINT and SIGTERM, and force one-byte writes on the Linux
launch report pipe. `python3 tests/native-imports.py` substitutes a
tool binary for a command that only calls `runChild`. The linker check
must reject the extra imports and preserve the original command.
