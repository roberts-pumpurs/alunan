# 0125. Grant standard error separately from standard output

Status: Accepted for the prototype

Scope: [Platform requirements](README.md#platform-requirements)

## Question

Can the WebSocket client write a diagnostic into a binary reply?
Can a slow diagnostic reader keep the socket open?

```sh
rg -n 'deliver|writeAll|Stderr|exchange|withConnection' examples/websocket/src/bin/{client.alu,command/mod.alu}
rg -n 'with_connection|close_stream' src/adr_0071_host_environments/network.c
rg -n 'StandardInput|Terminal|Stderr|handle ' examples/grep.alu
```

In the [client](../../examples/websocket/src/bin/command/mod.alu), `deliver`
writes reply bytes to stdout. The caller waits for `withConnection`
to return before reporting failure on stderr. Follow
[with_connection](../../src/adr_0071_host_environments/network.c)
to see the close attempt between the callback and that return.
The launcher can still redirect both streams to the same destination.
Review its redirections to determine whether the bytes can mix.

## Decision

Import `Stderr` from `std::io` and declare it in `needs` to write
diagnostics. An application effect named `Diagnostics`, `Input` or
`Output` requires a handler even when its operation has exactly the
signature of a standard operation. The [grep command](../../examples/grep.alu)
installs `StandardInput` and `Terminal` around its search. Follow those
two methods to see where the bytes go. The extra lookup lets a caller
substitute a memory handler without requesting a stream.

| Operation | Success | Failure |
| --- | --- | --- |
| `Stderr.write(data)` | A count at most `data.len()` | WriteError |
| [Stderr.writeWhenReady(data)](0171-task-output.md) on macOS and Linux | A count at most `data.len()` | WriteError |
| `Stderr.line(data)` | Unit after writing the payload and one LF | WriteError |

Use the [counted write rules](0119-stream-failures.md). A line failure
can leave a partial diagnostic. All three operations can wait.
Only `writeWhenReady` requires `Suspend`. A function
that promises `forbids Wait` cannot call them. A promise of
`forbids Stderr` excludes this channel even when stdout is available.
The application chooses what to do if a diagnostic fails. Grep and the
WebSocket client preserve the status of the original failure.

The [native adapter](../../src/adr_0071_host_environments/native.c)
uses the inherited standard error descriptor. The [WASI adapter](../../src/adr_0071_host_environments/wasi.c)
uses `cli/stderr` in each [command world](0087-wasi-commands.md).
Keep output state separate. A failed stdout binding must leave stderr
usable. On WASI 0.2 drop each acquired stream exactly once. On 0.3 use
the interface that created the stream to finish its transfer and drop
its future. Neither channel owns the other.

## Evidence

Run `alunan explain --host examples/grep.alu` to trace all three
stream requests. The [package tests](../../tests/packages.rs) reject
lookalike effects across check, build and run. The [native test](../../tests/library/io-errors.alu)
and [component test](../../tests/library/wasi-io.alu) write a diagnostic
after a failed stdout write, then check that stdout still reports its
original failure. [Component import checks](../../tests/wasi.py) cover
either channel alone, both together and neither.

The [WebSocket test](../../examples/websocket/verify.py) fills a pipe
attached to stderr and rejects an upgrade. It observes socket EOF
before draining any diagnostic bytes. SIGTERM interrupts the pending
write and the client exits with status 1.
