# 0186. Check a fresh WebSocket session in a reused slot

Accepted for [native dispatch](0182-native-dispatch.md) on one or two workers.

## Question

If a text sender closes mid-message, can a binary sender in the same
slot inherit its UTF-8 validation offset? Does a peer in another slot
keep its pending message?

```sh
rg -n 'MessageState|validated|readPhase' examples/websocket/src/frames.alu
rg -n 'free_slot|start_connection|close_stream|munmap' src/adr_0071_host_environments/network.c
rg -n 'observed_id|retire|stale|pthread_self|paused' tests/dispatch.py
rg -n 'represents|untouched|Reused|reused' verification/Dispatch.lean
```

Follow the call to readFrame on either side of the close. A descriptor,
slot or mapping address can occur again. Only the admission number in
the test trace distinguishes successive occupants unconditionally.

## Decision

[Instrument](../../tests/dispatch.py) each start with an atomic admission
number. The peer selects the actor. Check that the actor, worker,
slot and descriptor agree with the task that ran. Record fragment kind,
used length and validation offset before and after each frame. The
model uses one ASCII byte at the start and an empty continuation, so
the validation offset is one for pending text and zero otherwise.

Start text and binary messages. Close the text connection before its
final continuation. Wait for the close reply, EOF, dispatcher return
and mapping release before admitting a third peer. Require reuse of the
slot. Finish both binary messages with a ping between fragments.

[Replay](../../verification/Dispatch.lean) against the same session
history across both periods. Check disjoint storage for each live pair.
Prove the new admission still has its initial state when it starts.
The surviving peer keeps its existing state. The retired admission
cannot change during the second period. Both completed messages must
have their original kinds.

The harness checks the close and release sequence. Lean checks the
frame samples and the change of live bindings. Both depend on accurate
instrumentation.

## Two workers

The slot table is thread local. In a separate run, pause the first
worker after reading its first frame. Admit a second peer while that
worker waits on the test pipe. Require a second worker in the same
local slot. Release both only after both report their pending fragments.
Check both returns to the dispatcher in either order. The pipe and
admission counter exist only in the instrumented build.

Use the pair of pthread identity and slot to distinguish the two tasks.
The live workers must still use different descriptors and disjoint
mappings. Repeat the eight-frame schedule. Merge the worker identities
in the trace and require rejection. This checks two observed overlapping
tasks. It leaves other schedules and memory ordering open.

## Check

Run `python3 -Bu tests/dispatch.py`. Copy the old validation offset into
the new binary reader. The replies stay identical but the entry state
must fail. Attribute the new continuation to the retired admission and
require rejection even if its descriptor and mapping were reused too.
