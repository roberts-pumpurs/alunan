# 0151. Share a read deadline across a TCP exchange

Status: Accepted for macOS and Linux

## Question

Can a peer keep a WebSocket worker slot by sending one byte of an
unfinished HTTP request every few seconds?

```sh
rg -n 'deadline|readBefore|fn line|fn headers|ReceiveFailure' examples/websocket/src/handshake.alu
rg -n 'ReadDeadline|readBefore' src/adr_0071_host_environments/services.alu
rg -n 'receive_bytes|poll_delay|nearest|can_retry' src/adr_0071_host_environments/network.c
```

The [upgrade parser](../../examples/websocket/src/handshake.alu) gives
the entire header block ten seconds. Follow `headers` into `line`.
Every line borrows the same deadline. Previously the first byte
satisfied the initial wait. Each successful receive gave the peer
another 30 seconds. When every worker fills its [32 slots](0089-connection-scheduling.md),
a new connection waits until a worker releases one.

## Decision

Add two operations to [NetReceive](../../src/adr_0071_host_environments/services.alu).

* `deadline(stream, milliseconds)` takes a stream loan and a u32
  duration. It samples the monotonic clock once and returns a
  `Result<ReadDeadline, ReadError>`. A deadline carries a private
  timestamp. It grants no socket access and exposes no clock reading.
* `readBefore(stream, &deadline, &mut dest)` takes the same loans as
  `read` plus a shared deadline. It requires Suspend. A successful
  count fits the destination. An empty destination succeeds with zero
  even at expiry. For a nonempty destination, zero milliseconds means
  the deadline has already expired.

Passing the deadline explicitly leaves the stream's read policy intact.
The caller can reuse a deadline across calls or sockets. Each call
still needs NetReceive and the loan for that socket. The public type
has no constructor. Follow the [provider](../../src/adr_0071_host_environments/network.c)
to see the clock origin, rounding and the limit on each wait.

Check for expiry before copying buffered input or attempting a receive.
Expiry returns `ReadError.TimedOut` without advancing the buffer. A
receive that started in time can finish later. Report the bytes it
transferred. A blocked receive waits until the earlier of the ordinary
progress deadline and the supplied deadline. An interruption or a
short read cannot move the supplied deadline. The provider truncates
monotonic samples to milliseconds. A worker polls until its nearest
deadline, for at most 100 ms. Runnable tasks still force an immediate
poll. Thread scheduling can delay a return.

Both WebSocket roles start the deadline on entry to `headers`. The
server reads the request. The client reads the response after writing
its request. Both apply the existing initial read allowance of
ten seconds to the whole block. On a read failure the parser reports
the confirmed byte count in the current line. The server sends no
HTTP response when the request times out. The [client](../../examples/websocket/src/bin/command/mod.alu)
reports `UpgradeTimedOut` after closing the socket. A failed close
still gets a separate diagnostic. The [frame loop](../../examples/websocket/src/frames.alu)
allows an idle connection to wait between messages. The upgrade
deadline does not cover name lookup, connection setup or writes.

## Checks

Run `cargo test --locked --test packages read_deadline` and
`sh tests/linux.sh`. The [clock fixture](../../tests/library/read-deadline.c)
buffers two bytes and advances to expiry after a one-byte request.
The [caller](../../tests/library/read-deadline.alu) recovers the
second byte with an ordinary read. A second 25 ms deadline leaves
21 ms for poll and 8 ms after interruption. Readiness at expiry must
end the wait without another receive.

Run `python3 tests/native-imports.py`. The [link check](../../src/adr_0071_host_environments/linked.rs)
admits `recv` for `read` and `readBefore`. Creating a deadline or
waiting for readiness alone cannot add that import.

Run `sh examples/websocket/verify-all.sh`. The [worker fixture](../../examples/websocket/shutdown.c)
advances the clock to 9,979 ms during the first line. The incomplete
second line leaves 21 ms for poll. At expiry the [peer](../../examples/websocket/verify.py)
checks EOF and the release of the task mapping. The [client fixture](../../examples/websocket/client-close.c)
expires the response deadline after reading ahead, then reports an
interrupted close. The peer checks both diagnostics.

[Replay](0142-stream-replay.md) records the deadline request and the
bounded reads. Model time stays at zero. A zero duration expires
immediately. Other timeouts occur at [declared offsets](0143-stream-interruptions.md).
The [upgrade fixture](../../examples/websocket/model/FragmentCases.lean)
injects a read timeout after 21 bytes. Replay checks the resulting
bytes and return. The [test](../../tests/finite.py) also sets the duration to zero
and checks that replay stops before consuming the first byte. The
clock fixtures check elapsed time separately.
