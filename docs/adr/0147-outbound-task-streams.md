# 0147. Open an outbound socket inside a connection task

Status: Accepted for the native TCP provider

## Question

If eight WebSocket clients are waiting on an upstream server, which
socket gets the ninth reply? Can the ninth exchange finish on the
same worker?

```sh
rg -n 'Downstream|Upstream|withConnection|deliver|finish' examples/websocket-relay/src/main.alu
rg -n 'outbound_slots|CONNECTION_RESULTS|SERVE' src/adr_0039_native_backend/mod.rs
rg -n 'stream_at|current_task|wait_fd|socket_ready|close_stream' src/adr_0071_host_environments/network.c
```

[Downstream.deliver](../../examples/websocket-relay/src/main.alu) installs
`Upstream(&stream)` around one outbound request. Follow the callback to
`receive`, then follow `Peer.deliver` back to `Upstream.deliver`. The latter
writes the reply to its captured downstream stream. Its stream parameter
belongs to the upstream server. Each handler answers control frames on
the connection that received them.

## Shared handler state

Allow a handler to borrow a whole record with `&`. Require the same
access at the declaration and installation. The existing
[record restrictions](0063-stateful-handlers.md#borrowing-a-record)
exclude owned resources and borrowed fields. The handler can borrow
a `TcpStream` because the provider retains the descriptor and lends a
record identifying the stream.

The [installer](../../src/adr_0063_stateful_handlers/mod.rs) accepts
several shared loans of the same record. The
[checker](../../src/adr_0036_compiler_architecture/lower/records.rs)
lends every field through argument evaluation and the handled expression.
Another reader can use the record during that expression. A write,
move or conflicting exclusive loan fails during checking. The handler
gets no extra I/O authority. Sending still requires NetSend.

## Suspension and storage

Allow `withConnection` inside [serve](0083-scoped-streams.md).
Keep the ban on starting another listener loop or parallel group from
a connection task. A listener grant cannot authorize an outbound
connection. The relay needs both ALUNAN_LISTEN and ALUNAN_CONNECT.

Every [outbound scope](../../src/adr_0071_host_environments/connect.alu)
now requires Suspend, including calls with a pure visitor. A pending
connect can yield before the visitor starts. Existing callers whose
signatures omit Suspend must add it. A caller outside the scheduler
waits on the calling thread.

The [compiler](../../src/adr_0039_native_backend/frames.rs) computes
separate peak slot counts for the calling thread and a connection
task. At a call to `serve`, charge the callback's demand to the task.
An enclosing outbound scope remains live on the calling thread.
Sequential calls reuse storage. `alunan explain --host` shows both
counts when a task opens a connection. Different callbacks share the
largest task bound, so a smaller callback can reserve unused space.

The [provider](../../src/adr_0071_host_environments/network.c) reserves
each task's slots in its existing mapping before the array region.
Each slot has its own 16 KiB input buffer. Slot zero denotes the
accepted stream. Outbound calls use successive indices starting at one.
The provider checks the token address against the slot in the active
task or thread. The scheduler selects storage, while the stream loan
identifies the socket. Returning from a visitor consumes its
descriptor once, including when [close fails](0126-tcp-scope-results.md).

[TCP admission](0168-tcp-admission.md) uses the peak outbound depth to
leave room for upstream sockets before accepting a downstream peer.
A task waits on one descriptor at a time. The dispatcher polls the
descriptor that blocked the operation. Connect waits up to five
seconds and checks the pending socket error after readiness. Reads
and writes keep their [deadlines](0089-connection-scheduling.md).
All sockets of a task share its turn budget. Cancellation wakes a
blocked task so its nested scopes can return and release their sockets.
Ordinary computation and blocking host operations outside TCP can
still hold up a worker.

## Checks

* Run `cargo test --locked --test packages` and `sh tests/linux.sh`.
  The [nested test](../../tests/library/relay-scopes.alu) keeps one
  control socket on the thread. Two connection tasks each hold two
  outbound loans. The [fixture](../../tests/library/relay-scopes.c)
  withholds readiness from the first connection or write. The
  [peer](../../tests/library/relay-scopes.py) waits for the dispatcher
  to poll it before opening the second connection or requesting
  shutdown. It checks the buffered suffix on each socket and EOF.
* Run `sh examples/websocket/verify-all.sh` on arm64 macOS. The
  [relay test](../../examples/websocket-relay/verify.py) keeps eight
  upstream reads pending while a ninth client exchanges fragmented text
  and a 1 MiB binary message. It releases the eight requests in reverse
  order, checks descriptor counts and interrupts another upstream read.
  Both upgraded connections receive close code 1001. A closed upstream
  without a reply produces 1011 downstream. A failed downstream write
  ends that stream without appending a close to a partial frame.
  The same test then starts the parallel Alunan server and checks
  twelve distinct 1 MiB replies through the relay with Alunan clients.
