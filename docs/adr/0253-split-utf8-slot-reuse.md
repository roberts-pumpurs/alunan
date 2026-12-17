# 0253. Check split UTF-8 across workers and slot reuse

Accepted for [split UTF-8 dispatch](0245-split-utf8-dispatch.md).

## Question

Two workers use the same local slot number. One peer has sent `61 F0`,
the other `62 63 E2`. The first peer sends an invalid continuation.
When a new connection takes its slot, which bytes and validated offset
does each connection keep?

```sh
rg -n 'readPhase|MessageState|validated|utf8Prefix' examples/websocket/src/frames.alu
rg -n 'free_slot|prepare_task|munmap' src/adr_0071_host_environments/network.c
rg -n 'PROBE_WORKERS|parallel and split|if split|bindings' tests/dispatch.py
rg -n 'forget_offset|SplitReuse|Inherited' tests/dispatch_storage.py
rg -n 'theorem admission|def represents|theorem untouched|theorem finish' verification/Dispatch.lean
rg -n 'firstText|accepts|refines' verification/Storage.lean
```

Follow `readPhase` to the initial `MessageState` and `append` to the
slice that starts at `validated`. The [dispatcher](../../src/adr_0071_host_environments/network.c)
can reuse a slot after it unmaps the task. Follow the admission number
through [replay](../../verification/Dispatch.lean) to distinguish the
two occupants even if the descriptor and addresses repeat.

## Decision

Run the [storage test](../../tests/dispatch_storage.py) with two native
workers. The [probe](../../tests/dispatch.py) pauses each worker after
its first frame until both peers have different worker IDs and the same
slot number. The workers can park in either order. Match samples at
`readFrame` return and check the parks in the scheduler history.

In this run, only workers with no live task poll the listener.
The second peer stays connected, so only the first worker can accept
the replacement. Check the observed worker and slot again after admission.
This selects a schedule without depending on which worker wins a race.

[Storage.firstText](../../verification/Storage.lean) proves that a text
start immediately after admission enters with an idle tag and zero
counts. The model then holds just the new fragment. `SplitReuse.execution`
checks the recorded offsets and the [storage and scheduler replay](0214-live-dispatch-storage.md)
for the same run.

## Evidence and limits

Run with the pinned Lean packages available.

```sh
cargo build --locked
python3 -Bu tests/dispatch.py
python3 -Bu tests/dispatch_storage.py
```

The original echoes are `a!b` and `a🌍€`. The next two text messages
have validated offsets 1 and 2. A nonfinal `80` after `61 F0` leaves
offset 1 intact and closes that peer with code 1007. Its replacement
starts at 0, validates `new` before `F0`, and stays at 3 through
`9F 8C`. The other peer keeps offset 2 through a ping and receives
`bc€`. The replacement receives `new🌍!`.

A generated C variant forces offset 1 on the replacement after each
append. The replies and recipients match. Lean rejects the run and
accepts it after correcting only the offsets in the samples. Both
checks use the same counter history. Lean also rejects the retired
offset on entry, offsets copied between peers, the old eight-byte
echo and delivery to the other live peer.

The probe selects one schedule. The proof trusts the recorded addresses,
counts and socket observations. The replay checks at most four bytes
per fragment and 125 per message. It cannot rule out transient writes
between observations or establish correctness for other schedules and
inputs.
