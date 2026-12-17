# 0171. Let a connection wait for output space

Status: Accepted for macOS and Linux

## Question

Can a full stdout pipe keep a second peer on the same worker from
getting a reply?

```sh
rg -n 'serve|writeWhenReady|writeAllWhenReady' tests/library/task-output.alu
rg -n 'task_outputs|bind_inherited|write_when_ready|socket_ready' src/adr_0071_host_environments
target/debug/alunan explain --host tests/library/task-output.alu
```

With a blocking pipe, the first callback waited inside the worker's
poll loop. The second peer timed out. It received its reply only after
the parent drained 65,536 bytes. Even a readiness check before a
blocking write leaves a race. Another worker can fill the pipe first.

## Decision

The compiler follows each reachable `serve` callback through its calls
and installed handlers. For each stdout or stderr request it finds,
`explain --host` reports a launch requirement. If that descriptor is
open, it must have `O_NONBLOCK`. The [launcher](../../src/adr_0071_host_environments/launch.c)
checks with `F_GETFL` and exits with status 2 on a mismatch. A closed
stream stays [unavailable](0170-inherited-streams.md).

This also covers a direct write in an error branch that the callback
may never take. A launcher that redirects such a server to an ordinary
blocking pipe must supply a nonblocking writer. Changing the flag in
the child would also affect writers that share the open file description.
Output used only outside the callback has no new launch requirement.
A connection still cannot read stdin.

`write` and `line` can report `WouldBlock`. Their signatures exclude
[suspension](0005-suspension.md). Use `Stdout.writeWhenReady` or
`Stderr.writeWhenReady` with `Suspend` to wait for space. Each returns
a count bounded by the supplied slice. An empty slice succeeds with
zero. Follow the `WhenReady` handler in [writeAllWhenReady](../../src/library/writeAll.alu)
to see how the stdout helper resumes at the first unconfirmed byte.

On `EAGAIN` the [provider](../../src/adr_0071_host_environments/native.c)
parks the current [connection task](0089-connection-scheduling.md)
until the descriptor becomes writable or shutdown cancels the wait.
The next attempt can encounter a full pipe again. Outside a connection
task the calling thread waits. A command that only writes needs no
network grant. WASI has no binding for these new requests.

The host must keep the flags stable and supply a destination that
honors nonblocking writes. Regular files can still block on storage.
The provider gives writers no ordering guarantee or deadline. A full
pipe can keep one task waiting until shutdown.

## Checks

The [single-worker test](../../tests/library/task-output.py) fills both
pipes, completes a third exchange and drains only stdout. It then
closes the stdout reader and cancels the stderr wait. Run it with
`cargo test --locked --test packages task_output` or `sh tests/linux.sh`.

The [stream fixture](../../tests/library/io-errors.c) accepts one byte,
interrupts a wait and breaks the pipe after the next wait. Only the
unwritten suffix reaches the provider on each retry. The caller sees
`BrokenPipe` and one confirmed byte.

The [WebSocket client test](../../examples/websocket/verify.py) fills
a nonblocking pipe partway through a 1 MiB reply. One run checks the
entire reply after the reader resumes. Another interrupts the client
and checks the exact prefix and socket release.
