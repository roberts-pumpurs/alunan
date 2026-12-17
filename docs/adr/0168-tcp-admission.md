# 0168. Leave room for outbound sockets when accepting a connection

Status: Accepted for the native TCP provider

## Question

The relay has four free descriptors and two idle clients. Can a third
client take a descriptor that the first two need for upstream requests?

```sh
rg -n 'serve\(|withConnection' examples/websocket-relay/src/main.alu
rg -n 'outbound_slots|ALU_TASK_STREAMS' src/adr_0039_native_backend src/adr_0071_host_environments/mod.rs
rg -n 'admission_capacity|reserve_admission|admission_slots|retry_at' src/adr_0071_host_environments/network.c
```

[The relay](../../examples/websocket-relay/src/main.alu) can open one
upstream socket per downstream client. The third client waits in the
listen queue. Follow the [compiler's count](0147-outbound-task-streams.md)
to see how many sockets each task can hold at once. Run
`alunan explain --host --locked` in the relay package for the compiled
bounds. Source alone cannot tell you how many descriptors the launcher
left open.

## Decision

Keep the [32 tasks per worker](0089-connection-scheduling.md) limit.
Also bound the number of tasks across workers by the descriptors
available when the listener starts. The echo server needs one per
task. The relay needs two, even while its upstream socket is closed.
This trades idle connection capacity for the ability to make progress
on a message.

The [provider](../../src/adr_0071_host_environments/network.c) counts
usable descriptor numbers after binding the listener. It duplicates
the listener with `F_DUPFD_CLOEXEC`, closes the duplicate and starts
the next search above that number. This skips inherited descriptors.
A reported limit alone gave the wrong count on a Mac where a process
with a limit of 40 could open descriptors only through 24.

Stop counting at the largest demand the program can have. Allow for
outbound sockets held by each worker outside the callback. Divide
the remaining count by one plus the callback's peak outbound depth.
Round down. Fail launch if no task fits or closing a duplicate fails.
With 18 workers the echo server probes at most 576 descriptors.
Only one duplicate lives at a time. Neither client probes descriptors.

Workers share an atomic count of available tasks. A worker reserves
one before calling `accept`. If another worker changes the count,
retry with the updated value while space remains. Waiting for the next
poll after every conflict let the listen queue fill during a burst.
Return the reservation if setup fails, or after the dispatcher closes
the stream and releases the task mapping. Reads and writes on an
admitted connection need no access to the count.

Pass only waiting descriptors to `poll`. Even ignored entries counted
against a limit of 12 and caused a call with 33 entries to fail before
the first request. Omit the listener while the worker is full or the
shared count is zero. Keep serving existing tasks and observing
shutdown. An idle worker checks for space at the next poll wakeup,
at most 100 ms later under normal scheduling.

The count records launch capacity. It cannot reserve kernel resources
against later file opens or system-wide pressure. If `accept` reports
`EMFILE` or `ENFILE`, that worker omits the listener for 100 ms.
A pending connection can keep the listener readable for the entire
interval. Polling it again immediately would waste a worker. The
kernel can discard the connection that triggered the failure.
The retry applies to admission, never to an application message.

## Checks

Run `sh examples/websocket/verify-all.sh`.

* [The server test](../../examples/websocket/verify.py) leaves descriptor
  7 open with a limit of 13. On macOS eight clients finish their upgrades.
  One exchanges a message while a ninth waits. Closing another admits
  the ninth. All eight remaining peers receive close code 1001 on shutdown.
  On Linux the test counts open descriptors in `/proc` after the first
  upgrade. The x86-64 translator held six extra descriptors, leaving
  room for two clients.
* [The provider fixture](../../examples/websocket/shutdown.c) injects
  `ENFILE` on each worker's first accept attempt and checks the next
  poll before letting the queued upgrade proceed.
* [The relay test](../../examples/websocket-relay/verify.py) sets the
  limit to 14. The relay admits five clients with ten free descriptors
  and two with four. Every admitted client holds an upstream request
  open before any receives a reply.

Run `cargo test --locked --test packages native_launch_unwinds` for a
[failed probe close](../../tests/library/launch-order.c). The launcher
must release the listener and all three directory grants without
entering the program or retrying the failed close.
