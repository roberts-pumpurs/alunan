# 0123. Report cancellation at the interrupted transfer

Status: Accepted for the prototype

## Question

If the WebSocket server stops halfway through an echo, can it still
send a close frame?

```sh
rg -n 'ReadError.Cancelled|ReceiveFailure.Read|NetReceive.wait|fn fail' examples/websocket/src
rg -n 'request_stop|stdio_ready|ECANCELED|adopt\(' src/adr_0071_host_environments
rg -n 'shutdown_faults|client_shutdown' examples/websocket/verify.py
```

Follow [receive](../../examples/websocket/src/frames.alu) to the
[server](../../examples/websocket/src/bin/server.alu). It finishes a
reply before reading another frame. A cancelled read therefore leaves
an output boundary where the server can attempt a close. This depends
on the order of the calls in this application. The type of a TCP
stream alone says nothing about frame boundaries.

The earlier server checked a shared stop flag after the loop returned.
When the provider accepted only `he` of `hello`, the server appended
four bytes for close code 1001. The peer interpreted the first three
as the rest of the echo. A signal during a close reply could also
produce two closes.

## Decision

`NetReceive.wait(stream)` returns `Result<Unit, ReadError>`. Success
means the caller can try a read. That read can still return EOF.
The wait consumes no bytes. The frame loop wraps its failure in
`ReceiveFailure.Read(0, cause)`. Other reads keep their
[confirmed count](0116-tcp-transfer-errors.md).

Both `ReadError` and `WriteError` distinguish `Cancelled`, `TimedOut`,
`Interrupted`, `Reset` and `NotConnected`. An exhaustive read match
must cover these cases. A native provider may retry an interrupted
call that reported no bytes. On shutdown it checks the stop request
before retrying a blocked standard stream transfer. A successful short
transfer still reports its count.

During [HTTP upgrade](../../examples/websocket/src/handshake.alu),
a failed read propagates as `ReceiveFailure`. The server sends no
response on that path. The parser reports `HeaderError` separately.
A failed write of an HTTP error response still returns `SendFailure`.

After upgrade, only a cancelled read or wait prompts the server to send 1001. A
failed send ends the callback. A peer close or protocol error already
has its own reply. If the client has sent a close, a malformed response
ends the exchange without a second close. No endpoint can promise
delivery after the transport fails.

Native network commands install interruptible SIGINT and SIGTERM
handlers. For blocking stdin and stdout the provider checks readiness
at intervals of up to 100 ms before a transfer. It leaves inherited
file status flags alone. Direct calls on nonblocking streams retain
their usual `WouldBlock` result. [writeWhenReady](0171-task-output.md)
waits for space or cancellation. The single-threaded client can leave a pipe
transfer on a signal. This gives no deadline for a system call that
the kernel cannot interrupt, or for arbitrary work on another thread.

The provider releases an accepted descriptor once even if setup
fails before the callback starts. A failed release requests shutdown
and yields worker status 2. Retrying close could affect a new owner
of the same descriptor number.

## Evidence

Run [the WebSocket checks](../../examples/websocket/README.md#repeat-the-checks).
The [test provider](../../examples/websocket/shutdown.c) interrupts a
normal close, a protocol error close and a short echo. It also fails
socket setup and reports a close error after releasing the descriptor.
The peer checks the exact bytes through EOF and the launcher checks
the process status. Separate runs interrupt the client on stdin and
stdout while both ends of each pipe remain open.
