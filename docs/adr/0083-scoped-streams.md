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
POSIX launcher accepts one numeric IPv4 endpoint for each requested
role. `ALUNAN_LISTEN` authorizes binding a single listener.
`ALUNAN_CONNECT` fixes the sole destination. Reject malformed or missing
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
normal return, including an early error. An outbound call returns the
callback's status, or 2 if connection or release failed. A server
release failure requests shutdown and makes the worker return 2.
A process abort cannot guarantee protocol cleanup.

[Connection scheduling](0089-connection-scheduling.md) specifies how
suspension, backpressure and shutdown interact. Check the
[provider record](../../src/adr_0071_host_environments/provider.toml)
and [bindings](../../src/adr_0071_host_environments/services.alu) when
changing the host interface. The digest covers the provider sources.
It cannot establish the operating system's behavior.
