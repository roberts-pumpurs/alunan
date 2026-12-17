# 0157. Share a read deadline across WebSocket fragments

Status: Accepted for macOS and Linux

## Question

Can a peer keep a worker slot by sending an empty continuation every
twenty seconds? Can pings keep the client waiting for its first reply?

```sh
rg -n 'enum Phase|readPhase|state.idle|AwaitingClose|DeadlineReads' examples/websocket/src/frames.alu
rg -n 'fn read|readBefore' src/library/readExact.alu
rg -n 'receive_bytes|s->deadline' src/adr_0071_host_environments/network.c
```

A successful receive resets the [provider's progress timer](0089-connection-scheduling.md).
Each continuation used to buy another thirty seconds. The
[session](../../examples/websocket/src/frames.alu) now creates one
[read deadline](0151-tcp-read-deadlines.md) outside the frame loop.
Follow the installed handler to see which socket operation enforces it.
Follow `MessageState.finish` to see when the server can wait again.
The header of an individual frame cannot tell you when the timer started.

## Decision

Keep the read policy in the WebSocket library. A TCP provider cannot
tell whether a control frame interrupts a message. The session phase
determines the role, the time available and the next transition.

| Phase | When reads start | When this deadline ends |
| --- | --- | --- |
| Serving | Wait for input without a timer, then allow 30 seconds. | Complete one message or one control frame outside a message. |
| AwaitingReply | Allow 30 seconds after the client sends its request frame. | Deliver the first complete reply and send Close. |
| AwaitingClose | Allow three seconds after sending Close. | Receive the peer's Close. |

An empty first fragment starts a message. Empty continuations and
interleaved pings keep the same deadline. A client answers pings even
before the first reply byte. While awaiting Close it validates late
messages without delivering them. Either peer can disconnect or close
early. The client distinguishes an early close from a confirmed close.

Thirty seconds matches the provider's allowance for a single receive.
A slow transfer can now time out despite making progress. A server
that has received a complete message can wait indefinitely for the
next one. Idle peers still count toward the 32 slots per worker.

Expiry stops further reads, including reads of buffered bytes.
An operation already in progress can finish later. A pong uses its
own [write deadline](0153-tcp-write-deadlines.md). Delivering a
complete message can also take longer, for example when stdout blocks.
The deadline limits reads and cannot interrupt that work.

On timeout the server discards the incomplete message and releases
the socket. The [client](../../examples/websocket/src/bin/command/mod.alu)
reports a reply timeout after socket cleanup. A cleanup error gets
a separate diagnostic. The [relay](../../examples/websocket-relay/src/main.alu)
releases its upstream socket and sends code 1011 downstream on a
reply timeout. No part of an unfinished message reaches the caller.

## Evidence

Run `sh examples/websocket/verify-all.sh`. The [worker test](../../examples/websocket/shutdown.c)
advances the clock after two pongs during a fragmented message. The
second ping arrived in a fresh receive. The poll must still request
only 21 ms. The test interrupts that poll at expiry and checks EOF
and release of the task mapping. The [client test](../../examples/websocket/verify.py)
advances fifteen seconds per pong, with and without a first fragment.
It checks both the timeout and a forced close error.

The [relay test](../../examples/websocket-relay/verify.py) uses the
real clock. Its upstream sends pings after twelve and twenty-four
seconds. The downstream must see 1011 near thirty seconds. A second
client waits idle throughout, then completes an exchange.

The [replay checks](../../tests/finite.py) count three read deadlines
on each uninterrupted path, one for the upgrade, one for the
fragmented message and one for the close frame. Replay checks the
order of requests. The native tests check elapsed time.
