# WebSocket request relay

The [relay](src/main.alu) accepts a text or binary message, opens a
WebSocket connection to the configured upstream and returns one reply.
The [runtime package](../runtime/README.md) schedules downstream clients.
The downstream client can send another request after that exchange.
Each request gets a fresh upstream connection. Both sides use the
[WebSocket library](../websocket/README.md) with its 1 MiB message limit,
plain TCP and no authentication. The [two grants](../../docs/adr/0149-numeric-tcp-grants.md)
can select IPv4 and IPv6 independently.

`Downstream.deliver` passes the complete message to
`withConnection(bind(request, &upgrade, message))`. The
[shared records](../../docs/adr/0155-bound-records.md) keep the
upgrade fields and incoming bytes borrowed until the upstream call returns.
`request` sends the original opcode and payload with a fresh mask.
`Upstream.deliver` sends the reply without a mask on the downstream socket.

A [failed forward](../../docs/adr/0159-wrapped-transfers.md) ends that
socket without appending a close frame. The [write fixture](partial.c)
allows two payload bytes through and fails the next write. The peer
checks the exact bytes through EOF, including when upstream cleanup
also fails.

Build the compiler from the repository root with `cargo build --locked`.
Then run these commands from this directory on arm64 macOS.

```sh
../../target/debug/alunan build --locked
../../target/debug/alunan explain --host --locked
uv run verify.py
```

The [full suite](../websocket/verify-all.sh) also runs twelve Alunan
clients through the relay to the parallel Alunan echo server. Each
client checks its own 1 MiB binary reply. The suite tests each of the
four downstream and upstream address family combinations
on macOS, with and without sanitizers, and on both Linux architectures.

For a manual exchange, start the [echo server](../websocket/src/bin/server.alu)
on 127.0.0.1:9001. Start the relay in a second terminal.

```sh
ALUNAN_LISTEN=127.0.0.1:9002 ALUNAN_CONNECT=127.0.0.1:9001 \
  target/aarch64-apple-darwin/relay/relay
```

Point the [client](../websocket/src/bin/client.alu) at 127.0.0.1:9002.
The relay sends the upstream upgrade to path `/relay` with Host
`upstream`. The launch grant fixes the destination.

This example uses one worker to exercise [concurrent socket scopes](../../docs/adr/0147-outbound-task-streams.md).
An upstream wait suspends that client's task. Other clients can proceed.
The [echo server](../websocket/README.md) uses all available CPUs.

The relay [budgets two descriptors](../../docs/adr/0168-tcp-admission.md)
per downstream peer. With four free descriptors it accepts two peers.
Both can send a request upstream while a third waits for admission.

The relay allows [thirty seconds](../../docs/adr/0157-websocket-message-deadlines.md)
to read the complete upstream reply. Pings do not extend that wait.
On expiry it drops the upstream socket and sends close code 1011
downstream. The [test](verify.py) keeps a second client idle during
the wait and checks that it can send another request afterward.

After forwarding a reply, the relay sends Close upstream. If the
[three-second read deadline](../../docs/adr/0151-tcp-read-deadlines.md#reading-frames)
expires, it releases the upstream socket and sends close code 1011
downstream. The client can receive its reply before that failure.
