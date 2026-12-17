# 0170. Bind standard streams before opening files or sockets

Status: Accepted for macOS and Linux

## Question

Where does the WebSocket client write a reply if its launcher closed
stdout and the TCP socket took descriptor 1?

```sh
rg -n 'fn deliver|writeAll|OutputFailed' examples/websocket/src/bin/command
rg -n 'bind_standard_streams|directory_grant|prepare_host' src/adr_0039_native_backend/entry.rs
rg -n 'bind_inherited|ALU_BIND_STDIO|F_GETFD' src/adr_0071_host_environments
rg -n 'input_fd|output_fd|diagnostics_fd' src/adr_0039_native_backend/runtime.c
```

Follow [Client.deliver](../../examples/websocket/src/bin/command/mod.alu)
through [writeAllWhenReady](0171-task-output.md) to the stdout writer. Previously the writer used
descriptor 1 unconditionally. When the peer replied with `hello`,
the client wrote those five bytes into the connection before its
masked close frame. The peer expected a frame header.

## Decision

The [native launcher](../../src/adr_0071_host_environments/launch.c)
checks each reachable standard stream before it acquires a directory
or socket. The compiler selects the streams from the program's host
requests. A command that opens neither resource needs no extra check.
Core-only commands acquire no streams.

Use `fcntl(F_GETFD)` once per selected stream. For output reachable
from a [connection callback](0171-task-output.md), use `F_GETFL` to
check the nonblocking flag in the same call. Retry on interruption.
If the descriptor is closed, leave the stream unavailable for this
invocation. Any other inspection failure ends startup with status 2
before the first grant acquisition. Keep open descriptors and their
flags intact. The launcher can still redirect stdout and stderr to the
same destination.

An unavailable stream reports the ordinary closed descriptor error on
a nonempty transfer. A zero-length transfer still succeeds. The client
closes the socket, reports the output failure on stderr and returns 1.
The [file adapter](../../src/adr_0071_host_environments/files.c) can
still append to a file on descriptor 1 through its own grant.

To find the destination, a reader has to check the descriptor table
at entry to native `main`. A shell redirection alone cannot tell you
which descriptors a loader has reopened. The provider does not duplicate
descriptors or track foreign code that replaces them after startup.

## Checks

* `sh examples/websocket/verify-all.sh` exercises the [client](../../examples/websocket/verify.py)
  with a broken pipe and with stdout closed. The peer checks for EOF
  immediately after its reply.
* `cargo test --locked --test packages` runs a [callback](../../tests/library/inherited.alu)
  with neither NetReceive nor NetSend. The [driver](../../tests/library/inherited.py)
  closes each standard stream in turn. It checks the other two streams,
  the callback result and the absence of bytes on the socket.
  Search the [launch test](../../tests/packages.rs) for `FAIL_INSPECTION`.
  It interrupts the first stdout check and rejects any probe of an unused
  stream. A separate run fails inspection before the directory opens.
* `sh tests/linux.sh` repeats the callback check and verifies that the
  [log](../../tests/library/inherited-file.alu) contains only the append.
  The [fixture](../../tests/library/closed-streams.c) can close descriptors
  after translation and before entry. On a host without `openat2`, the
  file test duplicates a log supplied by the shell after checking that
  real lookup reported `Unsupported`.

## Distinguishing an unavailable writer from a broken pipe

Can the client distinguish a missing stdout descriptor from a reader
that went away after two bytes?

```sh
rg -n 'Closed|BrokenPipe|Uncertain' tests/library/{inherited,io-errors}.alu
rg -n 'IO_CLOSED|IO_PIPE|write_prefix' src/adr_0039_native_backend/runtime.c
rg -n 'from_write|BADF' src/adr_0064_streaming_input/mod.rs
```

Match `WriteError.Closed` for a native descriptor unavailable for writing
with `EBADF`. This includes a descriptor open only for reading. The
cause alone cannot say who closed a descriptor. Match
`WriteError.BrokenPipe` for `EPIPE`. Keep a catchall for other errors.
WASI stream termination keeps its [existing mapping](0119-stream-failures.md).
It carries no POSIX descriptor number.

The [fixture](../../tests/library/io-errors.c) accepts two bytes, then
reports each failure on a separate transfer. The caller sees the same
confirmed count with different causes. An unrelated `EIO` reaches the
catchall. Run `cargo test --locked stdio_failures`, `sh tests/linux.sh`
and `python3 tests/lean.py` for the native adapters and the exported
[pattern match](../../verification/patterns.alu).
