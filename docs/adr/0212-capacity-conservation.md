# 0212. Prove admission capacity for every finite worker schedule

Accepted for the [scheduler model](0100_formal_verification/0108-concurrency.md)
and [checked admission operations](0207-admission-atomics.md).

## Question

A worker has unmapped a connection but has yet to increment
`admission_slots`. Can another worker reserve the last slot while
the first worker still owes that increment?

```sh
rg -n 'reserve_admission|free_slot|munmap|admission_slots' src/adr_0071_host_environments/network.c
rg -n 'cmpxchg|rollback|retire' tests/admission_ir.py
rg -n 'requiredAtomics|delta|valid' verification/Admission.lean
rg -n 'advance|inductive Steps|Agreement|Steps\.(conserves|capacity|restored)' verification/Scheduler.lean
rg -n 'nativeCapacity|saturated|drain' tests/{dispatch.py,DispatchCapacity.lean}
```

Only if some other unit is free. Follow `serve_connections` past
`s->mapping = NULL` to the fetch-add. Until then the first slot still
counts against the limit. In the [four-worker example](../../tests/DispatchCapacity.lean),
one slot awaits retirement, another is live and a third is in setup.
The fourth worker loaded one, loses the comparison and reads zero.
In this schedule, setup fails and rollback makes one unit available.

## Decision

Use [`Steps`](../../verification/Scheduler.lean) to append one event
at a time. Any worker can take the next step. A slot is a worker
number paired with its local array index. Both are unbounded natural
numbers. A worker consults only that slot's phase and the counter
value at its operation. Task events leave the counter unchanged.
The signed counter uses the deltas in [`Atomics`](../../verification/Admission.lean).

The native dispatcher must enforce these local rules.

* Load for an idle slot. After a failed weak comparison, retry with
  the observed value, even on a spurious failure. Zero ends the loop.
  Only a successful comparison against a positive expectation reserves.
* Roll back once if setup fails. Otherwise start the task with its
  admission number and descriptor. A task can finish without a frame.
  A recorded frame must match the live task and return by park or completion.
* After completion, release the mapping and return the reservation
  for that admission once. Reuse starts with a new load after the return.

`Steps.conserves` proves by induction that these steps admit a
[budget replay](0193-admission-accounting.md). `Agreement` identifies
the held slots exactly and matches each pending comparison to its
local expectation. For every prefix, `Steps.capacity` proves that
the signed counter equals the free count, held slots are distinct,
and free plus held equals the initial limit. The limit must fit a
nonnegative signed 64-bit integer. Every intermediate count then fits
as well. The schedule can end during any attempt. If every slot is
idle, `Steps.restored` proves that no attempt or reservation remains
and the counter equals the limit.

[Dispatch](../../tests/dispatch.py) instantiates the prefix theorem
with the operations extracted from the optimized server. For live
runs, `Steps.ofOrder` builds the same steps from the slot projections
and counter observations. The checker no longer needs to assume a
successful budget replay or equality of the final and initial counts.

## Trust and limits

Assume one initialization before the workers run, no other writers
and a sequentially consistent order in which each operation reads
the preceding write. Poll loads can be omitted because they never
write. Trust the compiler, hardware and IR extractor as in ADR 0207.
The extractor checks sites and operands. Follow the C branches to
check ownership and which return executes. A duplicate rollback
would let workers admit more connections than the limit allows. Lean does not derive the
local rules from C. Admission numbers identify occupants in the
probes. The proof checks matching numbers within a lifetime and does
not require globally fresh numbers.

Slot projections allow more schedules than the dispatcher, including
independent attempts on different slots of one worker. This loses the
order between those slots. The [live trace check](0203-worker-traces.md)
separately preserves each worker's order and trusts probe coverage.
Conservation gives no guarantee that a worker runs again, cleanup
succeeds, or a reservation survives a process crash.

## Check

With the protocol dependencies prepared, run `cargo build --locked`
and `python3 -Bu tests/dispatch.py`. The test audits theorem axioms,
runs the one-worker, two-worker and reuse schedules and recompiles
the admission mutations. The four-worker fixture also checks stale
expectations, stale retirement, duplicate rollback, a reservation
at zero, early reuse and two successes on the last unit. The last
case passes both local checks and violates the counter's read rule.
