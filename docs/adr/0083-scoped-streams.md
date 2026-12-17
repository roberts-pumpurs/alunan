# 0083. Lend one TCP stream to a connection callback

Status: Accepted for the prototype

## Question

Which peer receives the pong? Who closes the socket if the upgrade
fails or a read stops partway through a frame?

```sh
rg -n 'TcpStream|Peer.send|fn closeFrame' examples/websocket/src
rg -n 'with_connection|start_connection|s->done|close\(' src/adr_0071_host_environments/network.c
```

Follow the stream parameter through the [frame loop](../../examples/websocket/src/frames.alu)
and the selected handler. The provider owns the descriptor. Follow
the callback return to see the close. The earlier prototype picked
the worker's current connection. A helper could change that selection
while another helper still expected to use it.

## Decision

Require explicit imports, declared operations and launch grants. The
POSIX launcher accepts one [numeric IPv4 or IPv6 endpoint](0149-numeric-tcp-grants.md)
for each requested role. `ALUNAN_LISTEN` authorizes binding a single listener.
`ALUNAN_CONNECT` fixes the numeric destination. The
[named scope](0150-resolved-tcp.md) can try several granted endpoints
under a separate Resolve grant. Reject malformed or missing
endpoints at startup. A command argument or HTTP Host field cannot
redirect the socket. Bind and listen before calling main. An outbound
connection can still fail when the program requests it.

The [client](../../examples/websocket/src/bin/client.alu) calls
`withConnection` with a [bound callback](0088-bound-callbacks.md).
Each [server worker](../../examples/websocket/src/bin/server.alu) calls
`serve(connection)`. Both scopes require NetClose. Their acquisition
effects are NetConnect and NetAccept respectively. Only the provider
can acquire a descriptor or close it. It lends a shared `&TcpStream`
until the callback returns. The private field prevents construction
and projection. An application cannot move the loan out of its scope.
A stream argument identifies the peer. NetReceive authorizes reads
and NetSend authorizes writes. Both operations require Suspend.

The [provider](../../src/adr_0071_host_environments/network.c) stores
the token with its slot and checks the address when resolving a loan.
There is no descriptor conversion. A visitor returns before the slot
can be reused. It must exclude escaping raises. Close runs once on
normal return, including an early error. An [outbound call](0126-tcp-scope-results.md)
preserves the [callback value](0145-typed-tcp-results.md) or setup error alongside any release
failure. A server release failure requests shutdown and makes the
worker return 2.
A process abort cannot guarantee protocol cleanup.

[Connection scheduling](0089-connection-scheduling.md) specifies how
suspension, backpressure and shutdown interact. Check the
[provider record](../../src/adr_0071_host_environments/provider.toml)
and [bindings](../../src/adr_0071_host_environments/services.alu) when
changing the host interface. The digest covers the provider sources.
It cannot establish the operating system's behavior.

## Nested outbound calls

Can a callback open a second connection and still read the rest of the
first reply? Search [the client test](../../tests/library/nested-streams.alu)
for `outer`, `visit` and `withConnection`. Follow the callback passed
to `visit` to see which sockets overlap. The earlier provider had one
outbound slot per thread. It returned 2 before attempting a second
connection, even when the program passed every source check.

Each live outbound call now has its own slot. Nested calls still use
the same launch grant. Each slot contains a descriptor and 16 KiB
of read-ahead storage. The [compiler](../../src/adr_0039_native_backend/frames.rs)
counts one slot for the native scope inside `withConnection`,
then adds the largest nested requirement. It follows callback
arguments and installed handlers. Sequential calls can reuse storage.
A handler with several operations contributes the largest requirement
of any operation. This can reserve more slots than one execution uses.

Run these commands from the repository root after building the compiler.

```sh
alu=target/debug/alunan
src=tests/library/nested-streams.alu
"$alu" explain --host "$src"
"$alu" build "$src" -o target/nested-streams
python3 tests/library/nested-streams.py target/nested-streams
```

The report gives two slots per thread. The [peer](../../tests/library/nested-streams.py)
waits for one connection from every worker. It sends two bytes on the
outer connection. Each worker reads the first byte, opens and closes
two inner connections in sequence, then reads the remaining byte.
The outer callback returns Int. The two inner callbacks return
`Reply.First` and `Reply.Second` through the same forwarding helper.
The peer checks the reply and end of stream on all three sockets.

The WebSocket client needs one slot. Its generated code has no depth
counter. The WebSocket server reserves 32 incoming slots per worker
and no outbound slots. [Available descriptors](0168-tcp-admission.md)
can limit how many slots the process fills. A callback under `serve` can
[open outbound sockets](0147-outbound-task-streams.md). The compiler
reports the per-task count separately. All calls to `withConnection`
require Suspend because a pending connect can yield.
