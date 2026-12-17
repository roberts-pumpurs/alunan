# 0126. Preserve both outcomes of an outbound TCP scope

Status: Accepted for the prototype

## Question

Did the WebSocket client fail to connect, or did it print the reply
and then fail to close? What if an Int callback itself returns 2?

```sh
rg -n 'fn exchange|withConnection|FinishError' examples/websocket/src/bin/{client.alu,command/mod.alu}
rg -n 'ConnectionResults|finish\(' src/adr_0071_host_environments/connect.alu
rg -n 'connect_remote|with_connection|close_stream' src/adr_0071_host_environments/network.c
```

The [client](../../examples/websocket/src/bin/command/mod.alu) chooses
its diagnostic after the socket scope returns. Follow the
[scope](../../src/adr_0071_host_environments/connect.alu) through
[finish](../../src/adr_0018_finish/finish.alu) to see how it combines
the two results. The extra call keeps that decision in Alunan.
A reader still needs the [provider](../../src/adr_0071_host_environments/network.c)
to see which system call failed and when it consumed the descriptor.

## Decision

Keep the [stream loan and grants](0083-scoped-streams.md). The callback
originally returned an Int. [ADR 0145](0145-typed-tcp-results.md)
generalizes that value to T. The native scope returns two values,
one for setup and the callback, the other for cleanup.
The public `std::net::withConnection`
returns `Result<T, FinishError<T, ConnectError, SocketCloseError>>`.

| Outcome | Meaning |
| --- | --- |
| Ok(value) | The callback returned this value and close succeeded. |
| Err(FinishError.Work(open)) | Setup failed. Either no socket existed or its release succeeded. |
| Err(FinishError.Cleanup(value, close)) | The callback returned this value and close failed. |
| Err(FinishError.Both(open, close)) | Setup failed and releasing the partially prepared socket also failed. |

Only a completed setup can call the visitor. Keep every callback value,
including 2 and negative values. The [command](0072-program-entry-points.md)
decides which of those values can leave the process. A failure to
supply the launch grant still prevents entry.

Report refusal, timeout and cancellation as `ConnectError.Refused`,
`TimedOut` and `Cancelled`. For a pending connect, use the socket error
returned by `getsockopt`. Preserve other native codes in `Io(usize)`.
Capture the cause before attempting cleanup. Invalidate an adopted
slot before close. On EINTR return `SocketCloseError.Interrupted`.
On other close failures return `SocketCloseError.Io(code)`.
Never retry the descriptor. Another owner could have acquired its number.
The numeric codes depend on the target.

The WebSocket command reports status 2 for setup or close failure.
It distinguishes a successful exchange, a failed exchange and failed
setup when close also fails. Received bytes can already be on stdout.
Retrying the exchange could repeat an application operation.

## Checks

Run `cargo test --locked tcp_setup_and_close` and `sh tests/linux.sh`.
The [fault provider](../../tests/library/connection-errors.c) keeps
real descriptors and controls the system call results. The
[caller](../../tests/library/connection-errors.alu) checks twelve scopes.
Seven enter a callback. Three return Int. One returns 2 with a successful close.
Another returns -7 and a close error. A failed socket option and a failed
close preserve two distinct native codes. A signal during a pending
connection returns cancellation and releases the socket.

Run `uv run verify.py` in [examples/websocket](../../examples/websocket/README.md).
The [test client](../../examples/websocket/client-close.c) closes the
real descriptor, reports EINTR and aborts on a second attempt.
The driver checks stdout, stderr and status after a valid reply,
a rejected upgrade and a refused connection.
