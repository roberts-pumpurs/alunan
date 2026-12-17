# 0108. Scheduling, crashes and recovery

Status: Proposed

[Native dispatch](../0182-native-dispatch.md) checks two live
connections on one worker against the fragment model, including
[slot reuse](../0186-slot-reuse.md).
[Worker traces](../0203-worker-traces.md) connect each observed frame to a live reservation on one or two workers.
[Admission atomics](../0207-admission-atomics.md) check the optimized counter operations against each recorded prefix.
[Capacity conservation](../0212-capacity-conservation.md) follows from local slot transitions and sequentially consistent counter reads.
[Reservation returns](../0222-admission-returns.md) relate compiled branches to rollback and retirement in that model.
[Consecutive messages](../0235-consecutive-fragment-sequences.md) preserve a live binding while resetting fragment state.
[Split UTF-8](../0245-split-utf8-dispatch.md) checks each validator offset while a second peer completes a binary message.
[Slot reuse across workers](../0253-split-utf8-slot-reuse.md) checks that the replacement starts at zero while the other peer keeps its own offset.
[Replacement placement](../0262-replacement-listener.md) checks both workers under the production listener condition.
[The first frame](../0266-replacement-first-frame.md) preserves any progress other peers made since the new admission.
[Delayed admission](../0268-replacement-lifetime.md) also allows other peers to act after retirement and before a replacement joins.
[Extended lengths](../0274-extended-dispatch-lengths.md) check the assembled echo after slot reuse and a full ping.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

[The finite retry check](../0138-retry-model.md) records the model,
replays and limits of the first implementation.

## Context

Can cleanup run after an external action succeeds and the worker dies?
Search `rg -n 'defer|report\(|Output.line' examples/stream.alu`.
Trace ordinary error propagation to deferred cleanup. A process crash
has different semantics. The example alone provides no recovery protocol.

## Decision

For protocol models use a set of actors with private frames, shared
volatile state, durable records, in-flight operations and independent
service state. At each step choose an enabled actor or environment action.
Interleave at every observable boundary. Treat transactions as atomic
only under a named isolation and commit contract. Keep lock acquisition,
release, waiting and cancellation visible. Record the clock assumption
behind expiry. The model owner identifies what each crash destroys.

Use this explicit transition table for the [finite fixture](0107-veil.md).

| Action | Guard and update |
| --- | --- |
| Acquire | Unpaid, free or expired lease, idle worker and remaining attempt. Consume one attempt, assign a fresh epoch and record it locally. |
| Prepare | Current epoch. Atomically create durable intent A if absent or read it. Save the key locally. |
| Send | Prepared worker submits one request with its captured key. Queue it independently of the worker. |
| Commit | Provider consumes a request under [deduplication](0106-effects.md) and queues a reply. |
| Lose | Consume one reply and the loss allowance. Permit timeout. |
| Expire | Mark the current lease expired. Old workers can still deliver outstanding requests. |
| Crash | Consume the crash allowance and erase one worker's local state. Preserve provider state, durable records and sent requests. |
| Restart | Restore an idle worker without a local key. |
| Acknowledge | Consume a matching reply. Persist paid only for the current unexpired epoch. Discard stale replies. |
| Finish | Release only a matching lease. Declare exhaustion only after outstanding work drains and no retry remains. |

Use the attempt number as epoch in the finite fixture. Route replies by
attempt. Timeout retires a waiting worker without recalling its request.
Allow expiry before timeout. A queued commit can follow a crash. Never
erase a pending provider action just because the local actor disappeared.

## Boundary and acceptance

This scheduler describes a protocol. Machine-level parallel execution
needs separate evidence for synchronization, memory ordering, runtime
and every writer. Reject implementation claims for unsupported atomics,
interrupts, DMA and foreign threads. See [interrupts](../0078-interrupts-and-concurrency.md).

Replay prepare, send, commit, crash, expire, acquire by another worker,
prepare, send and commit. Expect one charge with key reuse and two with
the fresh-key mutation. Delay the first reply until after reacquisition
and reject stale acknowledgement. Test a crash before send separately.
