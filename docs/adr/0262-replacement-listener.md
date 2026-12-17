# 0262. Check both workers under the production listener policy

Supersedes the scheduling restriction in [ADR 0253](0253-split-utf8-slot-reuse.md).

## Question

One peer closes with code 1007. The other still has `62 63 E2` in its
text buffer. Can the worker with that live peer accept the replacement?
Which bytes and validated offset does each peer keep?

```sh
rg -n 'free_slot|reserve_admission|accept\(listener' src/adr_0071_host_environments/network.c
rg -n 'contenders|reserved|bindings\[2\]' tests/dispatch.py
rg -n 'replacement_run|SplitLive|SplitReuse|Inherited' tests/dispatch_storage.py
rg -n 'Isolated|Verified.replacement|firstText' verification/Storage.lean
rg -n 'untouched|staysRetired|destination' verification/Dispatch.lean
```

Follow `free_slot` through the listener poll and reservation. A worker
with a live task can still have a free slot. Follow the admission number
through replay to distinguish two occupants of the same slot.

## Decision

Keep the native listener condition. In the generated C probe, pause
both workers just before the third connection's `accept`. Each must
have seen listener readiness and reserved capacity. Let one worker
start the replacement before the other calls `accept` and rolls back
its reservation. Run once with each worker first. This selects the
order without retrying a race.

Check both reservations in the log and read the actual worker and slot
at task start. In `SplitReuse` the replacement takes the retired slot.
In `SplitLive` it takes a different slot on the live peer's worker.
Both runs use the same frames and the same replay checks. The test
generates the two Lean namespaces, so search for `replacement_run`
to find their shared proof.

## Evidence and limits

Run both suites with the pinned Lean packages available.

```sh
cargo build --locked
python3 -Bu tests/dispatch.py
python3 -Bu tests/dispatch_storage.py
```

The probe records offset 1 on the invalid sender. In the original run
the live peer kept offset 2 through a ping and received `bc€`.
[ADR 0266](0266-replacement-first-frame.md) adds a continuation before
the replacement's first frame. [ADR 0268](0268-replacement-lifetime.md)
moves that continuation before admission and sends `!` after it.
The live peer keeps offset 6 through the ping and receives `bc€!`.
The replacement starts at zero and keeps offset 3 through `9F 8C`.
It receives `new🌍!`.

[Storage.Verified.replacement](../../verification/Storage.lean) applies
across any finite interval between retirement and replacement
admission in an accepted replay. The first text frame can follow
any finite sequence of other peers' actions. That read preserves the
other peer's current message on either worker.
The old admission stays retired. The new peer starts idle with zero
counts and holds only the new fragment after the read.

For each placement a compiled variant forces offset 1 after each
append by the replacement. The socket replies and recipients still
match. Lean rejects the trace and accepts it after correcting only the
offsets. Separate checks reject reuse of the old admission, a collision
with the live slot, copied offsets, stale bytes, and delivery to the
wrong peer.

The probe needs room for one live peer and two reservations. It
observes two schedules and trusts the recorded addresses, progress
fields, and socket reads. Lean checks the histories and exact replies
within the replay bounds of four bytes per fragment and 125 per
message. It does not prove which worker the OS will schedule or rule
out writes between observations.
