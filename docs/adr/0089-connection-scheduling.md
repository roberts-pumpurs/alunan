# 0089. Suspend a connection without stopping its worker

Status: Accepted for the prototype

## Question

If one client stops reading and another sends half a frame, can a
third client finish an exchange on the same CPU?

```sh
rg -n 'interleaved|blocked_reader|partial upgrades' examples/websocket/verify.py
rg -n 'park\(|switch_task|poll\(|munmap' src/adr_0071_host_environments/network.c
```

The [Alunan server](../../examples/websocket/src/bin/server.alu)
declares Suspend. Follow reads and writes to the
[provider](../../src/adr_0071_host_environments/network.c) to see
where execution can switch. The earlier implementation parked a
connection only between messages. A blocked transfer then occupied
an entire worker.

## Decision

A [worker](0082-scoped-parallelism.md) serves up to 32 live connections.
Run one scoped callback per accepted stream. It keeps its stack,
read-ahead bytes and array storage while suspended. Reserve 1 MiB of
stack with a guard page, 16 KiB for input and the compiler's array
bound rounded up to a page. Map the stack and arrays at admission.
Unmap them after the callback returns to the dispatcher. The memory
cost scales with active peers. A full worker stops accepting.
[The shared descriptor count](0168-tcp-admission.md) can also pause
admission while a worker has free slots.
[Outbound calls](0083-scoped-streams.md#nested-outbound-calls) use a
separate set of slots. A [callback on the server scheduler](0147-outbound-task-streams.md)
can connect to the granted upstream. A blocked connect, write or read
parks the task on the corresponding descriptor.

A blocked receive or send yields to poll. Resume on readiness, error,
deadline or shutdown. Give a busy connection a turn of at most 64
socket attempts before yielding. This is cooperative. A computation
that never calls the provider can still monopolize a worker. Tasks
never migrate. The provider saves and restores the compiler's array
cursor when switching stacks. Sharing that cursor would let another
connection overwrite a suspended message.

The server waits without an idle timeout between messages. The provider
allows ten seconds for the first read and resets a 30-second progress
timer on receipt. The WebSocket library also limits reads across a
[whole upgrade](0151-tcp-read-deadlines.md) or
[fragmented message](0157-websocket-message-deadlines.md).
A blocked write gets up to
three seconds. A [frame deadline](0153-tcp-write-deadlines.md) can
shorten that wait even if earlier writes made progress.
A successful short transfer advances the caller by the confirmed
count. The echo loop finishes one reply before reading another message.
The kernel buffers and bounded input window apply backpressure.

A callback can also wait for [stdout or stderr](0171-task-output.md).
`writeWhenReady` parks the task when the pipe fills. The three-second
TCP write deadline applies only to sockets.

The [provider](../../src/adr_0071_host_environments/network.c) samples
the monotonic clock before each receive attempt. It installs the new
deadline only when the receive succeeds. An ordinary read of buffered
bytes skips the clock. [readBefore](0151-tcp-read-deadlines.md) checks
its deadline even for buffered bytes. If the clock fails while preparing
a wait, read or write, the operation returns the corresponding I/O
error. The caller keeps the [confirmed prefix](0116-tcp-transfer-errors.md).
Search for `can_retry` to follow readiness and interruptions. Either can
arrive after the deadline, so the provider checks time before retrying.

SIGINT and SIGTERM set an atomic flag. Each worker limits poll to the
nearest pending deadline or 100 ms, whichever comes first. On shutdown
the worker stops admission and resumes all blocked callbacks. The
server attempts close code 1001 after a
[cancelled read or wait](0123-transfer-cancellation.md). A blocked
peer may miss it. Close descriptors, retire task
storage, join workers and close the listener. There is no forced
cancellation of arbitrary user code.

The native implementation uses ucontext on the three tested POSIX
targets. Apple's implementation is deprecated. A new backend needs
its own evidence for stack switching and sanitizer integration.
The [live test](../../examples/websocket/verify.py) leaves partial
upgrades open and completes fragmented messages in reverse order.
On Linux run it with one permitted CPU to exercise all paths on a
single worker, including progress while a 32 MiB transfer is blocked.

The [test provider](../../examples/websocket/shutdown.c) tracks one
mapping per worker during the [parallel echo check](0082-scoped-parallelism.md#checks).
Each worker must release the original address and length. The test
closes half the connections before requesting shutdown. It checks
that those mappings have gone before signalling the rest. A separate
run fails guard page setup after the mapping succeeds. That worker
must unmap the region, close the connection and report status 2.

An interrupted poll gives the dispatcher no readiness information.
Discard all readiness flags, including the listener's. Still run tasks
that used their 64 operations and check deadlines before polling again.
Previously the worker restarted the loop on every interruption. A
signal could delay both a runnable echo and an expired read.

Search `test_poll` in the [test provider](../../examples/websocket/shutdown.c).
One case limits sends to one byte and interrupts each zero-timeout
poll. The other advances the monotonic clock past a blocked read's
deadline on the first interruption. The [driver](../../examples/websocket/verify.py)
requires progress before another poll and checks that the worker
releases each mapping. Readiness-dependent I/O still needs a successful
poll or a deadline.
