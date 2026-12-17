# 0235. Check consecutive fragmented messages on one admission

Accepted for [live WebSocket storage](0214-live-dispatch-storage.md).

## Question

A peer sends binary `abc`, then text `new` on the same socket. Another
peer continues its own message between text fragments. Which bytes and
opcode reach each peer?

```sh
rg -n 'append|finish|readPhase|let mut message' examples/websocket/src/frames.alu
rg -n 'ready|Sessions|exchange|finishEcho' examples/websocket/model/FragmentCases.lean
rg -n 'Sample.update|matchesStep|nextMessage|inMessage|finish|untouched' verification/Dispatch.lean
rg -n 'dispatch\(3,|mutate_echo|stalePayload|Stale|Wrong' tests/dispatch*.py
```

Follow `Session.run` into `readPhase`. The message array outlives each
call. The server starts each call with an idle fragment tag and zero
bytes used and validated. An echo can contain old bytes even when the
slot and admission counts are correct.

## Decision

Keep the [one-message case](../../examples/websocket/model/FragmentCases.lean)
and its terminal states for finite exploration and progress checks.
For dispatch, `ready` selects the initial snapshot after delivery.
Every frame still goes through `interleaved.reference`. The finite
fixture and dispatch use the same encoder. Readers must follow
`exchange` to see how each supplies its payload.

[Dispatch](../../verification/Dispatch.lean) keeps a snapshot and the
unfinished bytes for each admission. `nextMessage` proves that after a
finish, the next frame on that live admission uses the same binding.
It must start text or binary with its own bytes and type. Other peers
may run between those frames. `inMessage` proves that a continuation
appends its bytes and a ping leaves them alone. Both preserve the type.
`untouched` covers the other peers. `finish` checks the recipient and
the entire echo, clears the accumulated bytes, and preserves the live
bindings and admission history.

## Check

With the pinned Lean dependencies prepared, run `cargo build --locked`,
`python3 -Bu tests/dispatch.py` and `python3 -Bu tests/dispatch_storage.py`.

The [storage test](../../tests/dispatch_storage.py) observes the
replacement peer send `a` and `bc`, then `n`, a ping, `e` and `w`.
One compiled variant repeats the binary echo. Another sends the text
echo to the first peer. Both preserve the admission counter changes.
Lean rejects each run and accepts the same observations after correcting
only the output or recipient. Separate trace edits reuse the previous
opcode, payload or final frame.

## Limits

The proof covers finite replays with any number of messages. Dispatch
checks at most four ASCII bytes per fragment so the four-byte mask
never repeats. The 125-byte message limit keeps echo lengths in the short
WebSocket format. With ASCII, the validated text offset equals the
byte count. Pings occur only within a fragmented message.

The native test samples one such schedule. It checks bytes on the wire
and state at frame boundaries. It cannot establish that the server
erases unused array bytes or handles split UTF-8 characters correctly.
