# 0119. Keep the cause and the confirmed prefix on stream failure

Status: Accepted for the prototype

## Question

Did the caller finish the payload before the pipe closed? Can a retry
duplicate a line?

```sh
rg -n 'fn line|NewlineFailure|writeAll' src/library/{line,writeAll}.alu
rg -n 'WriteFailure|NewlineFailure' tests/library/io-errors.alu
rg -n 'SEND\(result\)|channel->failure' src/adr_0071_host_environments/wasi.c
```

Read [line](../../src/library/line.alu) first. Its question mark
propagates a payload failure before the newline request. A
`NewlineFailure` means the provider accepted the payload. To see which
bytes reached a peer, the reader still needs the peer's observations.
A successful local write cannot establish that fact.

## Decision

Use counted operations in the [standard library](../host/library.md).
Require `Stdin` for input and `Stdout` for output. The transfer loops
also declare `Stall`. An empty request transfers nothing. An empty
line still writes one LF byte.

| Result | What the caller knows |
| --- | --- |
| InputFailure.Read(n, cause) | The first n bytes contain input. The next request failed. |
| InputFailure.UnexpectedEof(n) | Input ended before the destination filled. |
| WriteFailure.Uncertain(n, cause) | The provider confirmed n bytes. The last request may have transferred more. |
| WriteFailure.WriteZero(n) | A nonempty request made no progress after n bytes. |
| NewlineFailure.Uncertain(cause) | The payload succeeded. The newline request failed. |
| NewlineFailure.WriteZero | The payload succeeded. The provider accepted no newline byte. |

A caller can match the phase and then the cause. The extra match
keeps counts local to the operation that produced them. Do not retry
an uncertain request automatically. The original `Stdout.line`
adapter remains available for code that expects only `WriteError`.
An application handler for `Output.line` still decides where to send
the line and can use memory without any host grant.

The [copy loop](../../src/library/copy.alu) checks the total before
appending a chunk. On input failure it reports the total already
appended. On output failure it includes the confirmed bytes of the
current chunk. A caller must account for the difference between the
input cursor and that total. The caller owns both handles throughout.

## Provider rules

The [checker](../../src/adr_0009_recoverable_errors.rs) exposes
`WouldBlock`, `Denied`, `Encoding` and `BindingError` on both error
types. [ADR 0123](0123-transfer-cancellation.md) adds `Cancelled`,
`TimedOut`, `Interrupted`, `Reset` and `NotConnected`.
`ReadError.Failed` covers other read failures. Write errors
also distinguish [Closed](0170-inherited-streams.md#distinguishing-an-unavailable-writer-from-a-broken-pipe),
`BrokenPipe`, `Full`, `Quota` and `WriteZero`.
A catchall write arm handles causes without a named constructor.
An impossible count cannot establish a slice bound.

The [WASI adapter](0087-wasi-commands.md) retains the terminal cause
after dropping a failed stream. In 0.3 a read can deliver bytes and a
terminal status together. Return the bytes first. Report the failed
future on the next positive read. Reject a count larger than the
destination before returning any bytes. On output, check the future
even when the consumer drops its end first.

## Evidence

Run `cargo test --locked --test packages`. The [stdio fixture](../../tests/library/io-errors.c)
checks every suffix, including an interrupted request, a zero count
and an error on LF. The [file fixture](../../tests/library/copy-errors.c)
accepts 2, 1 and 2 bytes before the next read fails. It later refuses a
write after accepting seven bytes across two chunks.

Run `python3 tests/wasi.py` with the [command tools](0087-wasi-commands.md).
The [controlled host](../../tests/wasi-io.mjs) fails the second chunk
of a 4,097-byte payload. It checks the two request lengths and counts
all live handles after the command returns. The [Alunan program](../../tests/library/wasi-io.alu)
checks the confirmed count, terminal cause and repeated requests.
