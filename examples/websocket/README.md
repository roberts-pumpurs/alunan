# WebSocket echo client and server

Start with the [server](src/bin/server.alu) and [client](src/bin/client.alu).
Both pass a borrowed TcpStream to the [upgrade](src/handshake.alu)
and [frame loop](src/frames.alu). The [network provider](../../src/adr_0071_host_environments/network.c)
owns the sockets, switches tasks and handles backpressure.

To follow a connection, read `main`, `worker` and `connection` in
the server. The [worker loop](../../src/adr_0071_host_environments/native.c)
starts one thread per available CPU. Each thread calls
`withConnections(serve, connection)`. The [runtime package](../runtime/src/lib.alu)
sets the connection limit, turn order and I/O budget.
Search for `serve_connections` and `close_stream` in the network
provider to see when the stream loan starts and ends. The
`explain --host` command below prints those paths for the selected target.

In the frame loop, `Session.readFrame` reads each header. `Role` determines
whether the peer must mask its bytes. `parseOpcode` and `Opcode.wire`
convert between bytes and [enum values](../../docs/adr/0127-fieldless-enums.md).
The [enum methods](../../docs/adr/0129-enum-methods.md) also classify
control frames and encode close codes. Follow `MessageState.next` to
see which fragments may follow a text frame. Even an empty first
fragment starts a message. The session uses a separate buffer for
control frames and tracks whether it has sent a close.

`MessageState.append` [checks UTF-8](../../docs/adr/0161-utf8-prefix.md)
as each nonfinal text fragment arrives. It keeps up to three bytes of a
split character for the next fragment. An invalid sequence triggers close
code 1007 even if the peer sends no final frame. `MessageState.finish`
checks the last suffix and returns a [borrowed Message](../../docs/adr/0131-borrowed-record-results.md)
that keeps the payload and opcode together. Only complete text and
binary messages reach `Peer.deliver`. The server echoes the bytes
directly from the receive buffer. The client writes them to stdout.
The client succeeds only on `Outcome.CloseConfirmed`.

To send a message, call `textMessage` or `binaryMessage`, then borrow
its [frame](../../docs/adr/0155-bound-records.md#websocket-senders).
The server already has a validated message in `Echo.deliver`.

```alunan
let frame = message.frame();
frame.sendServer(stream).mapErr(DeliveryError.Forward)
```

The client uses `frame.sendClient(stream)` to mask the bytes with fresh
entropy. For control frames use `pingFrame`, `pongFrame`, `closeFrame`
or a known code such as `CloseCode.Normal.frame()`. A caller cannot
attach a different opcode to validated bytes or send a continuation
as a complete message.

`Peer.send` returns the frame write error. A timeout during a pong or
close produces the same diagnostic as a timeout during the initial
send. `Peer.deliver` returns a [delivery error](../../docs/adr/0159-wrapped-transfers.md).
The echo handler preserves a failed socket write in `DeliveryError.Forward`.
The client preserves a failed stdout write in `DeliveryError.Output`.
Both keep the byte count from the failing write helper.

The client allows [thirty seconds](../../docs/adr/0157-websocket-message-deadlines.md)
to read the first complete reply after sending its message. Pings and
continuations leave that deadline unchanged. On expiry the client
prints `WebSocket reply timed out` on stderr and leaves stdout empty.

After sending Close, the client gives the peer
[three seconds](../../docs/adr/0151-tcp-read-deadlines.md#reading-frames)
to reply. Pings and partial frames share that deadline. Expiry keeps
the reply on stdout and prints `WebSocket close timed out` on stderr.
The exit status is 1, or 2 if TCP cleanup also fails.

The [relay](../websocket-relay/README.md) uses both roles in one task.
It forwards complete messages to the configured upstream and routes
each reply through a shared loan of the downstream stream. On a
cancelled read, `receive` attempts a close with code 1001 if the
session has yet to send one.

In the upgrade, `UpgradeHeaders.record` handles headers shared by
both roles. Follow `requestField` to see how the server validates a
key and `responseField` to see how the client checks the reply.
`finish` checks the required fields before it distinguishes a missing
version from an unsupported version. Only a successful upgrade returns
`Ok(())`. A rejection returns a `HeaderError`. A failed read or write
keeps its transfer error.

The [version proof](verify/Version.lean) checks that `validVersion`
rejects every field longer than three bytes. On macOS with Lean 4.36.0
installed through elan, run `cargo build --locked` and
`python3 -u tests/verification.py` from the repository root.
The test adds [a required claim](verification.toml) to a temporary
copy of the package. Ordinary builds need no Lean installation.
See [ADR 0140](../../docs/adr/0140-required-lean-proofs.md) for the
review and lock steps. In the copy with the claim enabled, run
`alunan verify graph version --level evidence --locked` to see which
[definitions and axioms](../../docs/adr/0146-evidence-graphs.md) the
specification and theorem use.

The [fragment model](model/Fragments.lean) checks that pings preserve
the message type. Search `FragmentCases.interleaved` in [the wire
test](verify.py) for the corresponding exchange. The [model
declaration](fragments.toml) runs separately from the version proof.
[ADR 0141](../../docs/adr/0141-finite-models.md) shows how to replay
the four steps and render the full nine-state graph.

Can another session's ping change a binary reply into text? Search
for `Sessions`, `sameTypeAcrossSessions` and `finishOpcode` in
[FragmentCases](model/FragmentCases.lean). Lean checks every finite
interleaving of independent model sessions, with one message per
identity. A step updates only the selected session. The proof assumes
that isolation. The native tests exercise worker storage and concurrent
transfers. They do not prove that every native schedule satisfies it.

[ADR 0142](../../docs/adr/0142-stream-replay.md) explains how replay
calls [connection](src/bin/server.alu) with a simulated stream.
With 4,096-byte reads and writes, the upgrade, pong, text echo and
close take 39 requests. The one-byte schedule takes 332 requests. The [interruption tests](../../docs/adr/0143-stream-interruptions.md)
repeat the exchange with cancellation, timeouts, EOF and zero writes.
Run `python3 tests/finite.py` from the repository root after the
[Veil setup](../../docs/adr/0141-finite-models.md#running-the-checks).
The test builds a native server with a socket wrapper and compares
all 258 exchanges through EOF on macOS. [ADR 0148](../../docs/adr/0148-tcp-transition-coverage.md)
adds five paths to the text witness. They exercise binary messages,
repeated pings and continuations with no preceding ping.

The [delivery check](progress.toml) asks whether every fragmented
message eventually finishes. Without a fairness assumption on the
peer, a continuation can repeat forever. See [ADR 0144](../../docs/adr/0144-progress.md)
for the trace and the limits of that assumption.

The upgrade calls [SHA-1](../handshake-digest/src/lib.alu) and
[Base64](../base64/src/lib.alu) through the `handshake_digest` and
`base64_codec` dependencies in [the manifest](alunan.toml). The client asks the
host for random mask bytes. The [masking loop](../../src/library/bytes.alu)
uses caller storage and requires no host access.

For a failed transfer, follow `readExactWith` or `sendAllBefore` to the
[TCP helpers](../../docs/host/library.md#tcp-transfers). A partial
length ends the exchange. A complete length in the wrong format
triggers a protocol close.

Use an arm64 Mac with the Command Line Tools installed. From the repository root run

```sh
cargo build --locked
cd examples/websocket
alu=../../target/debug/alunan
"$alu" check --locked
"$alu" explain --host --bin server
"$alu" build --locked
bin=target/aarch64-apple-darwin/websocket
ALUNAN_THREADS=all ALUNAN_LISTEN=127.0.0.1:8080 "$bin/server"
```

The [package build](../../docs/adr/0154-package-build-outputs.md)
checks the linked client, named client and server before installing
any of them. A failed server link leaves the previous clients in place.
Even with `--bin server`, the compiler [protects package inputs](../../docs/adr/0169-build-inputs.md)
such as the [client command parser](src/bin/command/mod.alu) from `-o`.

From another terminal in this directory run

```sh
bin=target/aarch64-apple-darwin/websocket
ALUNAN_CONNECT=127.0.0.1:8080 "$bin/client" 127.0.0.1:8080 /echo 'hello'
```

For IPv6 loopback, start the server with the first command and run the
second in the client terminal. Quote the brackets in the shell.

```sh
ALUNAN_THREADS=all ALUNAN_LISTEN='[::1]:8080' "$bin/server"
ALUNAN_CONNECT='[::1]:8080' "$bin/client" '[::1]:8080' /echo 'hello'
```

A [listener grant](../../docs/adr/0149-numeric-tcp-grants.md) accepts
one address family. The numeric client never looks up a host name.
The [named client](src/bin/named.alu) adds a separate
[lookup grant](../../docs/adr/0150-resolved-tcp.md). For either
loopback server, run

```sh
ALUNAN_RESOLVE=localhost:8080 ALUNAN_CONNECT='[::1]:8080,127.0.0.1:8080' \
    "$bin/named" virtual.example /echo 'hello'
```

The resolver sees `localhost`. The HTTP peer sees `virtual.example`.
The client tries matching endpoints in resolver order until one
connects. Both binaries use the [same command module](src/bin/command/mod.alu)
to read input, send the message and report errors.

The client sends one text message, prints the first response without
adding a newline and closes. Add `--binary` after the message to send
argument bytes as binary. Replace the message with `--binary-stdin`
to read up to 1 MiB from stdin, including NUL bytes. An oversized
input or invalid UTF-8 text fails before connecting. Both clients
report the [zero-based byte offset](../../docs/adr/0156-unsigned-division.md)
of the first invalid or incomplete sequence on stderr. The client
[binds a shared Message](../../docs/adr/0155-bound-records.md)
that borrows the input buffer for the duration of the socket call. The first
two arguments supply the HTTP Host field and request path. The launch
grant selects the actual network destination. Use Ctrl-C to stop the server.

Both clients construct an [UpgradeRequest](../../docs/adr/0155-bound-records.md#websocket-upgrade-requests)
before reading stdin, looking up a name or connecting. Use a registered
name, IPv4 address or bracketed IP literal for Host. An optional port
must contain decimal digits and fit in 16 bits. The path starts with
`/` and can include a query. Use two hex digits after each `%`.
[The URI checks](../../docs/adr/0167-websocket-upgrades.md) reject
userinfo, raw commas in Host and fragments in the path. Allow up to
8184 bytes for Host and 8177 for the path to fit each 8192-byte HTTP
line. An invalid argument produces a diagnostic on stderr and status 2.

The server checks all offers, including any that follow `websocket`.
The client accepts a single `Upgrade: websocket` selection, ignoring
case. It rejects a second selection before sending a frame.

The client reserves stdout for reply bytes.
[writeAllWhenReady](../../docs/adr/0171-task-output.md) waits for
space in a full nonblocking pipe and resumes at the first unwritten
byte. There is no stdout deadline. The client reports network errors
on [stderr](../../docs/adr/0125-standard-error.md) after the TCP scope
returns. Status 1 covers input and WebSocket failures. Status 2 covers
usage errors, an oversized input, connection setup and cleanup failures.
The [scope result](../../docs/adr/0145-typed-tcp-results.md) keeps the
client's `Exchange` value even when close fails. Follow `SessionError`
in the frame loop to distinguish a malformed reply from a failed
delivery to stdout. If sending a frame and closing the socket both
fail, the client reports each failure on a separate line.
If the launcher refuses a grant, it exits with status 2 before `main`
can print a diagnostic. A malformed close can produce status 1 after
the client has already printed the reply.

The [upgrade](src/handshake.alu) and [frame loop](src/frames.alu)
implement [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455.html) over
plain TCP. The server echoes text and binary messages up to 1 MiB,
reassembles fragments, answers pings and checks masks, lengths, close
codes and UTF-8. Both roles allow up to 8 KiB per line, including the
opening line. Fields and the final blank line share [16 KiB](../../docs/adr/0172-delimited-reads.md).
Counts include CRLF. The first frame can arrive in the same read.
Neither endpoint negotiates extensions, subprotocols or TLS.
Use this example on a trusted local network. It has no authentication.

The server gives the request headers [ten seconds](../../docs/adr/0151-tcp-read-deadlines.md)
in total. A peer that keeps sending partial lines still loses its slot
at expiry. The client gives the response headers the same limit and
reports `WebSocket upgrade timed out` on stderr. Once upgraded, a
server connection can stay idle between messages. When input becomes
ready, the server allows thirty seconds to read the entire message,
including interleaved control frames. On expiry it discards incomplete
data and releases the connection.

Each endpoint gives an HTTP request or response ten seconds to write.
A [single frame](../../docs/adr/0153-tcp-write-deadlines.md) gets
thirty seconds across the header, mask and payload. A blocked write
still has a three-second limit. If a timeout cuts an echo short, the
server releases the socket without appending close bytes.

The server accepts WebSocket version 13. A well-formed request for
another version gets HTTP 426 with `Sec-WebSocket-Version: 13`, as
described in [RFC 6455 section 4.2.2](https://www.rfc-editor.org/rfc/rfc6455.html#section-4.2.2).
A missing, repeated or malformed version gets HTTP 400. If the peer
ends input or shutdown interrupts a read during the upgrade, the
server closes the stream without sending an HTTP error.

## Build for Linux

Put Zig 0.14.1 on PATH. The compiler uses zig cc with glibc 2.28 as
the baseline. From this package run

```sh
"$alu" build --locked --target aarch64-unknown-linux-gnu
"$alu" build --locked --target x86_64-unknown-linux-gnu
```

On the matching Linux system, pass the directory containing all three
executables to the test, for example
`uv run verify.py target/aarch64-unknown-linux-gnu/websocket`.

## Repeat the checks

Run `sh examples/websocket/verify-all.sh` from the repository root on
an arm64 Mac. The [script](verify-all.sh) builds the compiler and
all three commands, then runs the full suite on IPv4 and IPv6 loopback
in each of the six configurations below.

| Environment | Runs |
| --- | --- |
| macOS | Native and with address and undefined behavior sanitizers |
| Linux x86-64 | All CPUs available to the container |
| Linux arm64 | All CPUs, one CPU and two CPUs |

Install Xcode command line tools, Cargo, Zig 0.14.1 and uv. Docker
needs both Linux architectures and at least two CPUs. The script
uses the first and third CPU IDs when available to check a sparse
affinity mask. It installs the Python dependencies declared in
`verify.py` for each architecture before starting the tests.
The Linux containers use only loopback. Docker Desktop uses
translation for the x86-64 run on Apple silicon.

### Single native run

Run `uv run verify.py` in this directory. The script starts temporary
loopback endpoints and uses an independent Python implementation for
each direction. It checks bad upgrades, control frames, fragments,
length boundaries, grant refusal, concurrent peers, slow-reader
backpressure, descriptor counts and shutdown. It holds a partial
upgrade open per worker, then completes every upgrade. It checks
threads and sockets through `ps` and `lsof` on macOS and procfs on Linux.
On an 18-CPU system the test opens 72 concurrent peers, delays a
reader through a 32 MiB transfer and checks 36 shutdown close codes.
A second slow reader stays blocked during shutdown. The test checks
that the process joins its workers within four seconds. Linux uses
the process affinity mask. Darwin uses the online CPU count.

The test starts the client with [stdout closed](../../docs/adr/0170-inherited-streams.md).
The peer checks that the reply never comes back as raw TCP bytes.
The test interrupts the client while it waits on input and while
its output pipe is full. A separate run drains a full nonblocking pipe
and checks all 1 MiB of the reply. The test also fills stderr, rejects the upgrade and
checks that the socket closes before the client waits to report the
failure. It interrupts the server during a frame
header, an extended length and a payload. Each of those three
peers receives exactly one close with code 1001.

With no arguments the test also compiles a temporary server with
[injected failures](shutdown.c). It checks the bytes through EOF
when shutdown interrupts a close or a partial echo. It checks status
2 when releasing a rejected socket fails. See the
[cancellation rules](../../docs/adr/0123-transfer-cancellation.md).
The [test client](client-close.c) reports an interrupted close after
consuming its socket. The driver checks the diagnostic and any reply
bytes after success, a rejected upgrade and a refused connection.
For prebuilt binaries, pass the test server as the second argument
and the test client as the third.

The same test server pauses one echo per worker inside `send`.
It releases the workers only when every one has reached that call.
The test checks all replies and tracks each task mapping until its
worker releases it. On 18 CPUs it checks nine normal closes before
signalling the other nine. It also forces guard page setup to fail
and checks that the worker releases the mapping before exit.

Each worker can serve up to 32 streams. The server also counts
[available descriptors](../../docs/adr/0168-tcp-admission.md) at launch.
With room for eight peers, a ninth can wait while the others exchange
messages. The test closes one stream and checks that the ninth peer
finishes its upgrade. A separate run fills all 576 slots on
18 CPUs and checks that client 577 waits until one stream closes.
Allow at least 600 open files per process for this run. Check the
limit with `ulimit -n` before starting the test.

A partial message or blocked write
suspends one connection. The test also interleaves fragmented messages
across more peers than workers, then finishes them in reverse order.
On Linux restrict the process to one CPU to check that a single worker
keeps the other connections moving.

### Single sanitizer run

To test the generated C with AddressSanitizer and UndefinedBehaviorSanitizer run

```sh
mkdir -p target/sanitized
for name in server client named; do
    "$alu" dump-c --locked --bin "$name" > "target/sanitized/$name.c"
    xcrun clang -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
        "target/sanitized/$name.c" -o "target/sanitized/$name"
done
xcrun clang -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -include shutdown.c target/sanitized/server.c -o target/sanitized/stop
xcrun clang -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -include client-close.c target/sanitized/client.c -o target/sanitized/close
uv run verify.py target/sanitized target/sanitized/stop target/sanitized/close
```

[Worker lifetimes](../../docs/adr/0082-scoped-parallelism.md),
[stream ownership](../../docs/adr/0083-scoped-streams.md) and
[connection scheduling](../../docs/adr/0089-connection-scheduling.md) describe the
limits on resource use and the shutdown sequence.
