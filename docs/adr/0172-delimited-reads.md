# 0172. Stop a TCP read at the first delimiter

Status: Accepted for macOS, Linux and TCP replay

## Question

If a peer sends its first frame with the HTTP headers, which read
receives the opcode? What happens if complete fields already occupy
16,383 bytes and the peer keeps the connection open?

```sh
rg -n 'fn headers|fn line|left|capacity' examples/websocket/src/handshake.alu
rg -n 'readUntilBefore|TooLong|UnexpectedEof' src/library/readLineBefore.alu
rg -n 'receive_bytes|memchr|received \+=' src/adr_0071_host_environments/network.c
```

Follow the slice passed to [line](../../examples/websocket/src/handshake.alu).
It limits the bytes that the parser can consume. Follow the
[provider](../../src/adr_0071_host_environments/network.c) to distinguish
those bytes from the bytes that the kernel already supplied. The
provider can have the opcode in its buffer before the parser returns.

## Decision

`NetReceive.readUntilBefore(stream, &deadline, delimiter, &mut dest)`
performs one short read. It copies at most the destination length and
stops after the first matching byte. The returned count includes that
byte. The provider keeps the suffix for the next stream operation.
A short read can end without a delimiter. An empty destination succeeds
with zero even at expiry. For a nonempty destination zero means EOF.
Use the same [deadline and cancellation rules](0151-tcp-read-deadlines.md)
as `readBefore`. The operation requires a stream loan, NetReceive and
Suspend. It grants no way to acquire a socket.

The provider already buffers input. Searching that buffer avoids one
host request per byte and keeps a second buffer out of the application.
The cost is another method in the [native bindings](../../src/adr_0071_host_environments/bindings.rs)
and [interpreter](../../src/adr_0036_compiler_architecture/interpret/replay.rs).
Replay searches only the bytes allowed by the destination, schedule
and next interruption.

[readLineBefore](../../src/library/readLineBefore.alu) repeats the read
with LF and one absolute deadline. It requires Stall as well. A line
that ends exactly at capacity succeeds. If the destination fills
without LF, including an empty destination, return `LineError.TooLong`.
The caller owns the full prefix. EOF and read failure carry the number
of bytes already copied. The helper leaves CR intact and accepts bare
LF. HTTP requires CRLF and checks it in the parser.

Both upgrade roles allow 8,192 bytes for the opening line and 8,192
bytes per field line. Field lines and the final blank line share
16,384 bytes. All counts include CRLF. Limit each read to the smaller
of the line capacity and the remaining field budget. With fewer than
two bytes left after a field, reject immediately. The server sends
HTTP 400. The client closes without sending a frame.

## Checks

* Run `cargo test --locked delimited_reads` and `sh tests/linux.sh`.
  [The caller](../../tests/library/read-line.alu) uses a vertical bar,
  reads a CRLF split across two receives, fills a short slice, then
  checks the next line. The [fixture](../../tests/library/read-line.c)
  expires the deadline after three bytes and ends the next read at EOF.
* Run `sh examples/websocket/verify-all.sh`. [The peers](../../examples/websocket/verify.py)
  send an exact fit followed by a frame. They also withhold EOF after
  16,383 complete field bytes or an unfinished field at 16,384 bytes.
  Rejection must precede the ten-second upgrade timeout.
* Run `python3 -Bu tests/finite.py`. Check the first LF in each scheduled
  upgrade read and compare the native and interpreted replies through EOF.
