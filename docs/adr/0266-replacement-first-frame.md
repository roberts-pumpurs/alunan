# 0266. Allow other peers to act before the replacement's first frame

Extends the replacement proof in [ADR 0262](0262-replacement-listener.md).
[ADR 0268](0268-replacement-lifetime.md) removes the adjacency requirement
and updates the native test to send a continuation on each side of admission.

## Question

A worker admits a replacement while another peer holds `62 63 E2`.
That peer sends `82 AC` before the replacement sends its first frame.
Does the peer keep the completed character? Which offset does the
replacement start with?

```sh
rg -n 'contenders|bindings\[2\]|dispatch\(1, "Continue"' tests/dispatch.py
rg -n 'replacement_run|Isolated|Inherited' tests/dispatch_storage.py
rg -n 'firstText|Isolated|Verified.replacement' verification/Storage.lean
rg -n 'affects|untouched|staysRetired|Sample.update|represents' verification/Dispatch.lean
```

Follow the admission number through `step`. The two placements share
one generated proof in `replacement_run`. Match its sample numbers to
the calls to `dispatch` in send order.

## Decision

Keep retirement and replacement admission adjacent in
`Verified.replacement`. Allow any finite list of actions between
admission and the first text frame, including the empty list.
The replay must pass the same scheduler, storage and dispatch checks.
No intervening frame or retirement can target the new admission.

`firstText` uses `untouched` to show that the replacement keeps its
binding and empty message until the read. The retired admission stays
retired and keeps its last modeled message. The other peer keeps its
binding and message across retirement and admission. During the
interval it can append bytes or retire. The proof compares its state
immediately before and after the replacement's read. That read leaves
the peer's progress intact.

## Evidence and limits

Run with the pinned Lean packages available.

```sh
cargo build --locked
python3 -Bu tests/dispatch.py
python3 -Bu tests/dispatch_storage.py
```

In the original test, the continuation advances the live peer's
validated offset from 2 to 5. The replacement starts at 0 and validates
the first three bytes of `6E 65 77 F0`. The live peer keeps offset 5
through a ping and receives `bc€!`. The replacement receives `new🌍!`.

Lean rejects a trace that loses the continuation's progress. A compiled
variant forces the retired peer's offset of 1 on the replacement.
The replies reach the same sockets with the same bytes. Replay fails
until the test corrects the recorded offsets.

The native probe selects two schedules. Replay trusts the observed
addresses, progress fields and socket reads. It checks up to four bytes
per fragment and 125 per message. It cannot detect transient writes
between observations or predict which worker will accept a connection.
