# 0143. Require TCP replay and check interrupted transfers

Status: Accepted for one connection on macOS

[ADR 0148](0148-tcp-transition-coverage.md) extends the selected
witness below with five more paths through the fragment model.

## Question

If the server has sent a text frame header and the first byte of
`ab`, what happens when the next write fails?

```sh
rg -n 'Finish|cancelWrite|goingAway' examples/websocket/model/FragmentCases.lean
rg -n 'deliver|sendServer' examples/websocket/src/bin/server.alu
rg -n 'onMessage|DeliveryError|Peer.deliver|Cancelled' examples/websocket/src/frames.alu
rg -n 'sendAll|SendFailure' src/library/sendAll.alu
```

[sendAllBefore](../../src/library/sendAll.alu) returns the number of bytes
it confirmed before the failure. The [echo handler](../../examples/websocket/src/bin/server.alu)
returns [DeliveryError.Forward](0159-wrapped-transfers.md) with the
count and cause. Follow [Session.onMessage](../../examples/websocket/src/frames.alu)
back to the connection callback. It returns without sending anything
else. If it appended a close frame, the peer would take the first byte
of that frame as the missing `b`.

## Decision

A package that declares [TCP replay](0142-stream-replay.md) requires
both the finite model check and the concrete runs. Previously, a
handler could always send binary and still pass `alunan check`. Only
a separate replay caught that mistake.

Run the selected trace in `check`, `build`, `run`, `verify` and
`verify explain NAME`. A failure in a server claim blocks installation
or launch of a selected client in the same package. Selecting a client
still builds only that client. The
[example declaration](../../examples/websocket/fragments.toml) stays
outside the ordinary WebSocket manifest. The default build needs no
Lean installation.

Keep `verify explore NAME` and `verify graph NAME` available for
inspecting the model by itself. Use the [lock and replay commands](0141-finite-models.md#running-the-checks)
to save a model trace and replay it against the checked program.
Changing an interruption changes the model inputs. Review the new
lock before approving it.

### Terminal alternatives

The [model](../../examples/websocket/model/FragmentCases.lean) lists
possible interruptions on each exchange. Each one starts a fresh run
at the beginning of the connection. For each schedule, run the normal
path once and each interruption separately. Keep the step number from
the normal path even when execution ends early.

Count bytes within one phase and direction. A read or wait counts
input bytes and a write counts output bytes. At the specified offset,
the [provider](../../src/adr_0036_compiler_architecture/interpret/replay.rs)
returns the selected result on the next matching request. A transfer
that would cross the offset becomes a short success first. A wait
consumes no bytes. An empty buffer cannot trigger a fault.

A cancelled wait or read returns `ReadError.Cancelled`. A timed out
read returns `ReadError.TimedOut`. EOF returns zero. The fixture
specifies the exact reply allowed before return. After a cancelled
write, a timed out write or a zero write, the program must return
without another transfer. Check the whole write request against the
expected bytes, including any suffix the provider declines.

Reject an offset with no remaining byte, a duplicate outcome at one
offset or a write failure with a follow-up reply. Limit a single
trace to 64 runs across all schedules. Count repeated steps separately.
Each run has the [interpreter limits](0142-stream-replay.md#evidence)
and charges the requested write length against its work budget.

### Evidence

The [tests](../../tests/finite.py) check these 14 alternatives plus
the ordinary exchange for each of three transfer schedules.

| Phase | Interruption and confirmed bytes | Expected effect |
| --- | --- | --- |
| Upgrade | Cancel read after 5 or EOF after 8 | No HTTP reply |
| Upgrade | Read timeout after 21 | No HTTP reply |
| Upgrade | Write timeout after 12 | Only the HTTP prefix |
| Start text | Cancel read after 1 | Close with 1001 |
| Ping | Cancel write after 1 | Only the first pong header byte |
| Continue | Read timeout after 3 or EOF after 2 | No close |
| Finish | Cancel read after 6 | Close with 1001 |
| Finish | Cancel, time out or return zero after 3 output bytes | Text header and `a` |
| Peer close | Cancel the initial wait | Close with 1001 |
| Peer close | Cancel write after 2 | Only the close header |

The JSON field `outcome` reports the finite claim. Each entry in
`concrete` reports its own outcome, schedule, interruption and request
history. The interrupted request records `stop` and zero transferred
bytes. A missing interruption fails the run. A mismatch or model
violation returns one. An unsupported operation or exhausted budget
returns two. Keep the model result in both cases.

Changing the handler to append a close after a failed echo breaks nine
runs. Changing close code 1001 to 1000 breaks nine different runs.
The model still preserves the initial opcode in both programs.

The [native comparison](../../tests/stream_replay.py) runs outside
the verifier. It builds the Alunan server with a [test wrapper](../../tests/library/stream-replay.c)
and opens one loopback connection per run. It compares all reply bytes
through EOF. The wrapper limits socket calls and injects errors at
cumulative byte offsets. The wait case uses SIGTERM after the echo.
The native provider can read ahead, so socket call counts can differ
from Alunan request counts.

The finite model assumes successful transfers. Its state count
excludes these terminal alternatives. The tests cover the chosen
offsets and replies. They provide no timing guarantee or proof for
all schedules. The [live suite](../../examples/websocket/verify.py)
checks actual backpressure, shutdown and worker cleanup.
