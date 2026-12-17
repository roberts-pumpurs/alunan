# 0153. Share a write deadline across a TCP frame

Status: Accepted for macOS and Linux

## Question

How long can a slow reader keep an echo pending by accepting two bytes
at a time? Can the server append a close if the payload times out?

```sh
rg -n 'writeDeadline|sendAllBefore|prefix|sendServer|sendClient' examples/websocket/src
rg -n 'DeadlineWrites|writeBefore|sendAllWith' src/library/sendAll.alu
rg -n 'send_bytes|NetSend_deadline|socket_ready' src/adr_0071_host_environments/network.c
```

[sendServer](../../examples/websocket/src/frames.alu) shares thirty
seconds across the header and payload. Previously every short write
gave the peer another three seconds. The [echo handler](../../examples/websocket/src/bin/server.alu)
wraps a failed send in [DeliveryError.Forward](0159-wrapped-transfers.md).
Follow `Session.onMessage` back to `receive`.
The callback returns without appending a close. Those bytes would
become part of the unfinished echo.

## Decision

Add two [NetSend operations](../../src/adr_0071_host_environments/services.alu).
Both require a shared stream loan.

* `deadline(stream, milliseconds)` accepts a u32 duration and returns
  `Result<WriteDeadline, WriteError>`. The timestamp is private. A
  [ReadDeadline](0151-tcp-read-deadlines.md) cannot replace a write
  deadline. Each direction can start its own timer with the authority
  it already needs.
* `writeBefore(stream, &deadline, data)` requires Suspend. The confirmed
  count fits the input. Empty input succeeds with zero even at expiry.
  For nonempty input, a zero duration expires immediately.

The [provider](../../src/adr_0071_host_environments/network.c) uses
the earlier of the supplied deadline and the ordinary three-second
limit on a blocked write. It checks monotonic time after yielding its
turn and before attempting a send. At expiry the caller receives
`WriteError.TimedOut`. A send that started in time can finish later.
Keep its confirmed count. Neither an interruption nor a short write
moves the supplied deadline.

Allow a nonblocking send during shutdown. The server needs it to
answer a [cancelled read](0123-transfer-cancellation.md) with close
code 1001. A blocked send still stops on cancellation.

[sendAllBefore](../../src/library/sendAll.alu) installs `DeadlineWrites`
around the same transfer loop that `sendAll` uses. Follow the handler
to find the provider operation. That extra lookup keeps short writes,
zero progress and [failure counts](0116-tcp-transfer-errors.md) under
one rule. The count covers one helper call. The same deadline can
span several calls.

## WebSocket limits

Give each HTTP request or response ten seconds to write, matching
the peer's [header read allowance](0151-tcp-read-deadlines.md).
Give each frame thirty seconds, the ordinary receive interval for
an active stream. The client starts the frame timer after obtaining
the mask. The header, mask and all 16 KiB chunks share the timer.
These are application limits. A peer can receive fewer bytes than
the local provider accepted. Neither endpoint retries a failed frame.

## Evidence

Run `cargo test --locked --test packages tcp_` and `sh tests/linux.sh`.
The [clock fixture](../../tests/library/tcp-deadlines.c) accepts two
bytes of a five-byte request and advances to expiry. The
[caller](../../tests/library/tcp-deadlines.alu) gets the count and
the timeout. A six-second deadline still permits only three seconds
of waiting on one blocked write. The [compiler tests](../../tests/packages.rs)
check the private timestamp and the required effects. Run
`python3 tests/native-imports.py` to check that a deadline alone
cannot introduce a linked `send`.

Run `sh examples/websocket/verify-all.sh`. The [worker fixture](../../examples/websocket/shutdown.c)
advances the clock to 29,979 ms during the frame header. After two
payload bytes the worker has 21 ms left to poll. The
[peer](../../examples/websocket/verify.py) checks the prefix through
EOF and observes the release of task storage. The [client fixture](../../examples/websocket/client-close.c)
expires an HTTP request after `GET ` and a masked frame after one
chunk. The peer checks the exact bytes. Both cases report the
write timeout and the separate TCP cleanup failure.

[Replay](0142-stream-replay.md) records each write deadline. The
[test](../../tests/finite.py) sets the response duration to zero and
checks that the first write transfers nothing. A separate loop attempts
eight expired 1 MiB writes. The interpreter charges each request's full
length and reaches its work limit before the loop finishes. The replay clock
stays at zero. The native fixtures check elapsed time.
