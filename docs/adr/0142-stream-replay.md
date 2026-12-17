# 0142. Replay finite traces against a borrowed TCP stream

Status: Accepted for one connection on macOS

## Question

If a ping interrupts a text message, does the server echo text when
each write accepts just one byte?

```sh
rg -n 'session|schedules|wire|Finish' examples/websocket/model/FragmentCases.lean
rg -n 'connection|deliver|message.opcode' examples/websocket/src/bin/server.alu
rg -n 'append|finish|onMessage|Peer.deliver' examples/websocket/src/frames.alu
```

Follow [connection](../../examples/websocket/src/bin/server.alu) through
the HTTP upgrade and the installation of `Echo`. In
[Session.run](../../examples/websocket/src/frames.alu) a ping uses a
separate buffer. The last continuation calls `MessageState.finish`.
The handler reads the resulting message's opcode. The
[model](../../examples/websocket/model/FragmentCases.lean) predicts
the echo from the type it delivered.

## Decision

Add `replay = "tcp"` to a [finite job](0141-finite-models.md) to
interpret its checked Alunan root during `verify replay`. The
[WebSocket job](../../examples/websocket/fragments.toml) selects
`server::server.alu::connection`. The root takes one shared loan of
the toolchain's `TcpStream`, returns `Unit` and may require only
`NetReceive`, `NetSend`, `Stall` and `Suspend`. Reject an incompatible
root at lock time. Ordinary WebSocket builds have no verification job.
[ADR 0143](0143-stream-interruptions.md) extends the original replay
command to check interrupted transfers and requires replay for packages
that declare this job.

The [Lean adapter](../../verification/AlunanFinite.lean) attaches input
and expected output bytes to each transition. The model supplies setup,
finish and up to 16 pairs of positive transfer limits. Keep protocol
constants in the model. This duplicates part of the wire format, so a
reviewer must compare the fixture with the Alunan codec. A faulty
fixture can disagree with correct code.

First rebuild the finite graph and check each recorded transition,
including its bytes. Reject changes to the setup, finish or schedules.
Use fresh data from that graph for execution. The lock covers the
adapter, interpreter and [stream provider](../../src/adr_0036_compiler_architecture/interpret/replay.rs).
The trace also binds the checked program and original source locations.
Keep traces local. They include the fixture's bytes.

Start a fresh interpreter for each schedule. Phase zero supplies the
upgrade. The four actions supply a text fragment containing `a`, a
ping containing `?`, an empty continuation and a final continuation
containing `b`. The last phase supplies a normal close. The live
[wire test](../../examples/websocket/verify.py) places `a` in the
continuation instead. Together they check that an empty first or
middle fragment preserves the message type.

The root sends read, deadline, wait and write requests to the simulated
stream. A [read deadline](0151-tcp-read-deadlines.md) or
[write deadline](0153-tcp-write-deadlines.md) consumes no bytes.
The setup, pong, echo and close each request one write deadline.
The server requests read deadlines for the upgrade, the entire
[fragmented message](0157-websocket-message-deadlines.md) and the close.
Installed handlers execute in Alunan. Replay opens no sockets
and supplies no host grants.

A read stops at the phase boundary. During the upgrade a
[delimited read](0172-delimited-reads.md) also stops just after LF,
even if the schedule allows more bytes. A wait succeeds while input is
available. The program must consume the phase input before writing and
finish its reply before reading the next phase. Compare each requested
write and reject the first wrong byte, extra request or early return.
This order rules out pipelined exchanges.

## Evidence

Follow the [setup and replay commands](0141-finite-models.md#running-the-checks).
Add `--json` to `verify replay` to inspect `concrete`. Each request
records its occurrence, phase, operation, requested and transferred
counts and original file with a half-open byte range. The phase
identifies the model action even when every write points to
[sendAll](../../src/library/sendAll.alu).

| Max read | Max write | Requests including waits and deadlines | Result |
| ---: | ---: | ---: | --- |
| 4096 | 4096 | 39 | Matched |
| 2 | 3 | 155 | Matched |
| 1 | 1 | 332 | Matched |

The [tests](../../tests/finite.py) change the handler to echo binary.
The finite claim still holds. Each uninterrupted replay reports step 4, output byte
zero, expected `0x81` and received `0x82`. Changing only the model to
lose the fragment type reverses the mismatch and preserves the model
violation. A mismatch or a model violation returns one.

Each schedule allows 4,096 requests, a call depth of 32 and 8,388,608
work units. The interpreter charges local slots, blocks, instructions,
array bytes and path matching inputs. A limit returns unknown.
Unsupported operations and unknown results return two. The model
outcome stays separate. Matching all schedules demonstrates this
exchange under these transfer limits. General refinement and
concurrent connection scheduling remain open.
