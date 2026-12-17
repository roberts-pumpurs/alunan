# 0203. Check each worker's trace against the proposed admission order

Accepted for [native WebSocket dispatch](0182-native-dispatch.md).

## Question

Could a replay omit the failed accept before the first WebSocket
connection and still return every slot?

```sh
rg -n 'reserve_admission|start_connection|munmap|admission_slots' src/adr_0071_host_environments/network.c
rg -n 'observe_admission|accounting|mutations' tests/dispatch.py
rg -n 'preservesWorkers|advance|frameHeld|recycleRefines' verification/Scheduler.lean
```

Yes. A reservation followed by rollback leaves the free count
unchanged. Follow the two fetch-add sites in the dispatcher. One
returns a failed reservation. The other follows the release of a
task's mapping. Only the second has an admission number.

## Decision

Keep the original probe records alongside the order proposed by
[the test](../../tests/dispatch.py). A worker can pause after an
atomic operation and print its record after another worker prints.
Python searches for a compatible order using the observed old values.

[Lean](../../verification/Scheduler.lean) checks exact list equality
after filtering both histories by worker. Check workers present in
either history. The theorem covers every worker, including those with
empty traces. A retry retains both its expected and observed counts.
The order must also preserve the sequence of task records across
workers, including the two returns to the dispatcher in either order.

Replay [admission accounting](0193-admission-accounting.md) and each
worker's local slots over that same order. Only an unstarted reservation
can roll back. A start binds an admission and descriptor. Each frame
must return to the dispatcher through park or completion. Completion
requires a mapping release before retirement of that admission.
For each frame, `Certified.frameHeld` proves that its worker and slot
are still charged and its admission and descriptor are live.

Compare the task records with the bindings in the fragment replay.
Include the close frame's storage, completion and release. In the
[reuse run](0186-slot-reuse.md) the first admission closes before
the third starts in its slot. The other admission stays live. The
same samples must satisfy the fragment and wire checks.

## Scope

The [previous check](0193-admission-accounting.md) trusted the merge.
Lean now verifies a compatible order for the recorded executions. The
probes, parsing, peer observations, C compiler and host remain trusted.
The scheduler projection keeps each frame's binding. Python supplies
the model with the frame label, progress fields and bytes, and checks
the close exchange. Follow those probes to see what the theorem omits.
The check cannot detect unrecorded actions or prove that this order
was unique. Native memory ordering, other schedules, transient storage
changes and eventual progress remain open.

## Check

After preparing the Lean dependencies, run `cargo build --locked` and
`python3 -Bu tests/dispatch.py`. The test exercises one worker, two
workers contending for capacity, and reuse after a forced failed accept.
Drop, duplicate, move or change the failed attempt. Each edit still
balances the counter and passes the slot checks. Each must fail the
worker comparison. Replace a failed compare-exchange and its initial
load with one load of the updated count. Reject this substitution even
though the replay still balances. Change a descriptor consistently
in the frame samples alone. The fragment replay must pass and the
combined check must fail.
