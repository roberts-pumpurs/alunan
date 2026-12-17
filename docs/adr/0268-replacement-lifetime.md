# 0268. Allow peer progress between retirement and replacement admission

Extends [ADR 0266](0266-replacement-first-frame.md).

## Question

A peer holds `62 63 E2` when another connection closes. It sends
`82 AC` before the replacement joins and `21` before the replacement
reads its first frame. Which bytes and offsets survive slot reuse?

```sh
rg -n 'dispatch\(1, "Continue"|contenders|bindings\[2\]' tests/dispatch.py
rg -n 'replacement_run|Isolated|Inherited' tests/dispatch_storage.py
rg -n 'Verified.replacement|Isolated|firstText' verification/Storage.lean
rg -n 'theorem (liveOrRetired|staysRetired|admission|untouched|disjoint)' verification/Dispatch.lean
```

Follow admission numbers through `step`. The two worker placements share
the proof in `replacement_run`. Match samples to sends in order. The
action list also counts admissions, so the two continuations are samples
11 and 12 but actions 13 and 15.

## Decision

Allow any finite accepted history between retirement and admission.
Both this interval and the one before the first frame can include other
admissions and retirements. Either interval can be empty. Only the
second must exclude frames and retirement for the replacement.

Compare the peer's binding and message just before and after each
action that could disturb them. These actions are the original
retirement, the new admission, and the replacement's first read.
Requiring equality across an interval would rule out a peer append.
The peer must be live at the original retirement and have a different
admission number. It can retire in either interval. `liveOrRetired`
shows why its number remains unavailable to the replacement.

`staysRetired` preserves the old admission and its last modeled message.
For the first text frame, `firstText` derives the storage binding from
the actor's admission number and the distinct live bindings. The
replacement starts idle with zero bytes and zero validated bytes.
After the read it holds only its own fragment.

## Evidence and limits

Run with the pinned Lean packages available.

```sh
cargo build --locked
python3 -Bu tests/dispatch.py
python3 -Bu tests/dispatch_storage.py
```

Both workers poll the listener and reserve capacity before the probe
selects which one accepts. In both placements the peer's validated
offset advances from 2 to 5 to 6. It receives `bc€!`. The replacement
validates three bytes of `6E 65 77 F0` and later receives `new🌍!`.

With the same scheduler and storage logs, Lean rejects lost progress
on either side of admission, a copied offset, stale bytes, and a wrong
recipient. A compiled variant forces the retired offset of 1 on the
replacement. The replies still match. Correcting only the recorded
offsets makes that replay pass.

The proof covers accepted histories. The native probe selects two
schedules and trusts the observed addresses, progress fields, and
socket reads. This fixture uses up to four bytes per fragment.
[ADR 0274](0274-extended-dispatch-lengths.md) extends replay to longer
messages. Neither probe can detect writes between observations.
