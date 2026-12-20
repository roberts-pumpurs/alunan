# Schedule work in Alunan

```alu
handle roundRobin(2, 1) with Lines
```

The [streams package](tests/streams/src/main.alu) supplies work from stdin.
The [TCP adapter](src/lib.alu) uses the same loop with 32 slots and a
budget of 64. See the [handler contract](../../docs/reference/concurrency.md#implement-a-task-source).

## Serve TCP connections

Add the package to a sibling server's `alunan.toml`.

```toml
[dependencies]
runtime = { path = "../runtime" }
```

```alu
use runtime::serve;
use std::net::{TcpStream, NetAccept, NetClose, NetSend, sendAll, withConnections};

fn connection(stream: &TcpStream) -> Unit needs NetSend, Stall, Suspend {
    discard sendAll(stream, b"hello\n");
}

fn main() -> Int needs NetAccept, NetClose, NetSend, Stall, Suspend {
    withConnections(serve, connection)
}
```

Use a compiler built from this checkout. Run `alunan check` once to refresh
the lock, then `ALUNAN_LISTEN=127.0.0.1:8080 alunan run --locked`.
Connect with `nc 127.0.0.1 8080` from another terminal.

## Change the scheduling policy

[serve](src/lib.alu) runs on the calling thread. It admits up to 32
connections, gives each ready slot one turn per round and rotates the
first slot. A turn has a budget of 64 I/O operations. A blocked read
can yield earlier. CPU work between I/O calls runs uninterrupted.

To serve one peer at a time, call `roundRobin(1, 64)` in `serve`. To replace the scheduler,
pass your own named function in place of `serve`. The driver and connection
handler must both be free of captures. The driver may use `NetAccept`,
`Threads`, `MonoNow`, a private arena, `Stall` and `Suspend`. See the
[task group](../task-group/README.md) for a driver that combines those effects. The handler declares its own effects.

* `NetAccept.poll(limit)` waits for work, admits at most one peer into
  slots below the limit (1 to 32) and returns the total active count.
  Active slots can have gaps. Lowering the limit leaves existing peers
  in their slots. Keep visiting those slots until they finish.
* `NetAccept.ready()` returns a worker-local mask after polling. Bit zero
  selects slot zero. New peers, expired deadlines, readiness events and
  exhausted budgets all make a slot runnable. Consume the mask before
  polling again. A slot number can later belong to another peer.
* `NetAccept.resume(slot, budget)` runs a ready handler with a positive
  budget. Empty or waiting slots cost no handler calls.

The [native host](../../src/adr_0071_host_environments/network.c) owns the
listener grant, descriptor reservations, readiness, deadlines, stacks,
context switches and cleanup. Returning with live peers requests shutdown
across workers and unwinds the handlers before the scope ends. A host
failure can override the driver's exit status with 2.

The [HTTP fixture](../issue-http/server/src/main.alu) calls the driver
on one thread. The [WebSocket server](../websocket/src/bin/server.alu)
calls it on each worker started by `parallel`.

Run `python3 -B examples/runtime/verify.py /absolute/path/to/alunan` from
the repository root. The test exchanges data with two clients, then
replaces just the package source. The second driver returns 17 with a
peer waiting for input. The test checks EOF and the process status.
