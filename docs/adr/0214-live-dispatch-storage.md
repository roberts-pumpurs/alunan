# 0214. Check storage across WebSocket admissions and retirements

Accepted for [native WebSocket dispatch](0182-native-dispatch.md).

## Question

Three peers have unfinished messages. The middle peer closes. If the
server reuses its slot and descriptor, can the next peer finish the old
message? Can the other two peers still finish their own?

```sh
rg -n 'prepare_task|start_connection|switch_task|munmap' src/adr_0071_host_environments/network.c
rg -n 'MessageState|readFrame|let mut message' examples/websocket/src/frames.alu
rg -n 'observed_id|storage|recipient|misroute' tests/dispatch*.py
rg -n 'step|disjoint|untouched|staysRetired|finish' verification/Dispatch.lean
rg -n 'memory|schedule|refines' verification/Storage.lean
```

Follow the array cursor and stack through the context switch. Then
look at the actual arguments to `readFrame` in the generated C.
The descriptor alone cannot distinguish two occupants of the same
slot. The test assigns each start a new admission number. The replay
rejects a repeated number, even after retirement.

## Decision

[Replay](../../verification/Dispatch.lean) one list of admissions,
frames and retirements. Keep the live bindings and a list of all
admission numbers seen so far. Index the fragment state by admission.
Retirement removes the binding. The slot, descriptor and mapping can
return. The admission number cannot.

At every prefix of a successful replay, each live binding has a valid
mapping. The one-mebibyte message array fits below the stack and the
fragment tag lies on the stack. Live bindings must differ in both
descriptor and `(worker, slot)`. Their mappings share no byte. A frame
must match its entire live binding. Lean checks the entry and exit
state, both wire directions and the peer that received the reply.

`untouched` proves that a live peer keeps its binding and fragment state
through any segment without a frame or retirement for that peer.
`staysRetired` proves that a retired admission stays inactive and keeps
its final snapshot. New admissions start in the initial state.
`finish` ties the recipient and echo opcode to the sending peer and its
original message kind.

[Storage.lean](../../verification/Storage.lean) compares two projections
of the same actions. Follow `schedule` into the [worker checks](0203-worker-traces.md)
for starts, frames, completion and release. Follow `memory` for the
bounds after task preparation, the addresses at each frame and the
bounds passed to `munmap`. A retirement includes the close frame.
`Storage.accepts` requires every live binding to retire. A reader must
follow both projections to trace a close. Comparing them lets Lean
catch disagreement between the allocation and frame probes.

## Check

With the Lean dependencies prepared, run `cargo build --locked`,
`python3 -Bu tests/dispatch.py` and `python3 -Bu tests/dispatch_storage.py`.

The [storage test](../../tests/dispatch_storage.py) starts text, binary
and text messages on one worker. It closes the binary peer and admits
a fourth peer in the same slot. The replacement starts and finishes
its own binary message, then sends a fragmented text message on the
same connection. Both original text peers finish. A second build sends
the new text echo to the first peer. Lean rejects the observed recipient
and accepts the same trace with only that recipient corrected.

The test also rejects overlapping live mappings, a stale descriptor,
a retired sender, a repeated admission, a second retirement and missing
allocation or release records.

## Limits

The proof covers arbitrary finite lists of model actions. The native
runs cover specific schedules. [Consecutive messages](0235-consecutive-fragment-sequences.md)
extend each admission to multiple messages with bounded ASCII payloads.
Python checks the handshake and close exchanges. The probes, parsing,
peer observations, compiler and host remain trusted. The proof covers
recorded addresses and state at frame boundaries. It does not establish
safety of every native access, exclude transient changes or races, or
prove progress.
