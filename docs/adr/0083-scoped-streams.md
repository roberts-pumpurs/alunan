# 0083. Lend each worker one active TCP stream

Status: Accepted for the prototype

## Question

Can one connection read data already received for another? Who closes
a connection when the peer disconnects halfway through a frame?

```sh
rg -n 'NetAccept|NetClose|connection\(' examples/websocket/src/bin/server.alu
rg -n 'Stream|active|occupied|release_stream' src/adr_0071_host_environments/native.c
```

The [worker](../../examples/websocket/src/bin/server.alu) either parks
the current stream or closes it before requesting another. Follow
the provider to find its read buffer. A search for a socket variable
in Alunan cannot show that storage.

## Decision

Require explicit imports, declared operations and launch grants. The
POSIX launcher accepts one numeric IPv4 endpoint for each requested
role. `ALUNAN_LISTEN` authorizes binding a single listener.
`ALUNAN_CONNECT` fixes the sole destination. Reject malformed or missing
endpoints at startup. A command argument or HTTP Host field cannot
redirect the socket. Bind and listen before calling main. An outbound
connection can still fail when the program requests it.

The provider owns descriptors for a [worker invocation](0082-scoped-parallelism.md).
It offers no descriptor conversion. A successful connect or selection
lends the current stream to that worker. Only NetReceive, NetSend and
NetClose authorize reads, writes and release respectively. NetAccept
also permits returning a connection to the worker's poll set. A
subsequent selection can change which stream a helper sees. Withhold
NetAccept and NetClose from protocol helpers to keep their connection
fixed. This dynamic restriction costs a slot check per operation.
The launcher closes remaining slots on return, including error exits.

| Result of NetAccept.next | Meaning |
| --- | --- |
| 0 | Shutdown finished for this worker |
| 1 | New TCP connection |
| 2 | Parked connection with input, EOF or a socket error |
| 3 | Parked connection returned for shutdown |
| ReadError | Acceptance or polling failed |

Limit each worker to 32 slots. Keep 16 KiB of input per slot, including
bytes read ahead across a protocol boundary. Poll in rotation and stop
accepting when full. Deliver a positive short transfer immediately.
The [reader](../../src/library/readExact.alu) and
[writer](../../src/library/sendAll.alu) advance by that count. Writes wait for readiness for up to three seconds after a blocked
send. The server reads another message only after writing the current
reply. A slow peer can delay other slots on its worker. Other workers
continue. An incomplete message has a read timeout. Idle parked peers
require no timer.

SIGINT and SIGTERM set an atomic flag. Polling observes it within a
100 ms poll interval, subject to scheduling. Stop admission, return
parked connections for a close attempt, join workers and close the
listener. Abrupt process termination and a blocked peer give no
guarantee that a close frame reaches the network.

## Verification

Run the [reference project](../../examples/websocket/README.md).
The [binding declarations](../../src/adr_0071_host_environments/services.alu)
and [provider record](../../src/adr_0071_host_environments/provider.toml)
identify the trusted inputs. The checker compares their content with
the record before admitting a request. This detects unreviewed changes
to pinned files. It cannot certify the provider's physical behavior.
