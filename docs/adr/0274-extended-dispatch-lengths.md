# 0274. Check WebSocket lengths across slot reuse

Extends [live storage](0214-live-dispatch-storage.md) and
[replacement lifetime](0268-replacement-lifetime.md).

## Question

A text peer holds 125 bytes while the server reuses another peer's slot.
Can a full ping overwrite the last byte before the peer appends `!`?
Which length goes on the echo when the final continuation is empty?

```sh
rg -n 'fn prefix|readLength|fn append|fn readFrame|let mut control' examples/websocket/src/frames.alu
rg -n 'def masked|dispatch\(2,|range\(126' tests/dispatch.py
rg -n 'corrupt_after_ping|boundary|oversized|Damaged' tests/dispatch_storage.py
rg -n 'lengthBytes|masked|matchesInput|reply|theorem (ping|finish|untouched)' verification/Dispatch.lean
rg -n 'accepts|Verified|refines' verification/Storage.lean
```

Follow `readFrame` into `append` for data and into the separate control
buffer for a ping. Follow `prefix` for the echo. The receiver decodes
the length of each fragment. The sender encodes the whole message.

## Decision

Keep the [finite transition model](0148-tcp-transition-coverage.md).
Its `exchange` pairs payload bytes with one four-byte key and writes
a short length. Native replay now repeats that key from index zero on
each frame. `lengthBytes` encodes the length in one byte through 125,
then uses marker 126 and two big-endian bytes through 65,535.
Larger messages use marker 127 and eight big-endian bytes.

The two replays share the transition rules. A header change now
requires a review of the finite encoder in `FragmentCases.exchange`
and the native rules in `Dispatch.masked` and `Dispatch.reply`.
`Dispatch.finish` takes the opcode from `finishEcho` and requires the
recipient, length, and bytes of the assembled message. `Dispatch.ping`
requires a pong with the same payload and recipient. It preserves the
pending bytes, the live bindings, and every other peer's message.

## Evidence

With the pinned Lean packages available, run the following checks.

```sh
cargo build --locked
python3 -Bu tests/dispatch.py
python3 -Bu tests/dispatch_storage.py
```

In the one-worker run, admission 2 starts with bytes 0 through 124.
Admission 1 retires and admission 3 starts a binary message in its slot.
Admission 2 sends a 125-byte ping and gets all 125 bytes back.
`Live.boundary` checks the same binding and pending bytes after the
first 6 actions and again after 10. After 17 actions the message also
contains `!`. The last continuation adds no bytes. The socket receives
`81 7E 00 7E` followed by all 126 bytes. Admission 0 sends a 126-byte
masked continuation with header `80 FE 00 7E` and receives 127 bytes
of text.

A compiled variant flips byte 124 after the pong. Both runs record the
same reservations, rollbacks, and retirements. Only that echo byte
differs. Lean rejects the run. Repairing that byte alone makes the
same scheduler and storage logs pass.
Separate replay edits change either extended length to 125 or enlarge
the ping to 126 bytes. Lean rejects each edit.

## Bounds

Replay limits assembled data to the server's 1 MiB array and pings to
125 bytes. The longest live fragment is 126 bytes. Lean checks the
65,535 and 65,536 length encodings separately. The probe never sends
a message that large. Python still checks normal closes.

The [refinement](0100_formal_verification/0105-refinement.md) covers
accepted model histories. The native runs sample particular
[schedules](0100_formal_verification/0108-concurrency.md) and trust
the probes and socket reads. They cannot rule out writes that
disappear before the next observation.
