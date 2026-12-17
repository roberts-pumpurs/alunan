# 0222. Check which dispatcher branches return a reservation

Accepted for the [native capacity proof](0212-capacity-conservation.md).

## Question

If `accept` fails before the worker writes a descriptor, can the worker
skip rollback even though both fetch-adds still appear in the server?

```sh
rg -n 'reserve_admission|free_slot|prepare_task|s->done|munmap|admission_slots' src/adr_0071_host_environments/network.c
rg -n 'paths|setup|preparation_result|task_offsets|retirement' tests/admission_ir.py
rg -n 'ReturnPaths|requiredAtomics|afterReturn|Steps.capacity' verification/{Admission,Scheduler}.lean
rg -n 'compiled_mutations|nativeReturns|nativeCapacity|reuseRun' tests/dispatch.py
```

Guarding rollback with `if (fd >= 0)` leaks one reservation on each
failed accept. Follow the negative edge of `accept`. The selected
slot still has its original negative descriptor. The worker must test
that descriptor even when it never adopted a socket.

## Decision

Extend the [atomic checks](0207-admission-atomics.md) on optimized LLVM
IR from the uninstrumented WebSocket server. The [extractor](../../tests/admission_ir.py)
reads branch and switch targets. It follows every path from the winning
comparison to the join used by the zero-capacity exit. Reject cycles,
other exits, entries from outside the region and paths around the final
descriptor test.

The free-slot selection takes the scanned task on the negative descriptor
edge. A failed accept or a rejected socket leaves that descriptor alone.
Adoption stores the accepted descriptor. Failure of `mmap`, `mprotect`
or `getcontext` makes `prepare_task` return zero. The dispatcher then
stores minus one before closing the socket. The final test must read
the same slot. The extractor checks the direct descriptor writes and
which successor contains the increment.

After a successful `swapcontext`, follow the dispatched task's `done`
field. The extractor matches the field offsets against `prepare_task`
and `start_connection`. It checks the close, the mapping and length
passed to `munmap`, and the null store before the increment. Each return
block has one incoming edge and goes straight to its join.

[Lean](../../verification/Admission.lean) checks four ordered lists in
`Atomics.paths` alongside the memory orders and deltas.

| Branch | Required effects on the reservation |
| --- | --- |
| Setup failed | Roll back once. |
| Setup succeeded | Keep the reservation. |
| Task completed | Clear the mapping, then retire once. |
| Task parked | Keep the reservation. |

[Steps.afterReturn](../../verification/Scheduler.lean) starts with a
valid prefix and the slot in `reserved` or `done`. Given the current
counter as the old value, appending the extracted return events leaves
the slot idle and adds one to the counter. `nativeReturns` and
`nativeCapacity` use the same compiled operations as the live histories.
The return lemma covers adjacent events. The capacity theorem also
allows another worker to run between the clear and the increment.

## Trust and limits

Trust the Python translation of LLVM blocks, operands and field offsets,
including the eight-byte offset of the incoming descriptor. Different
compiler layouts can require changes to the extractor. Follow the
generated IR to check the match when the compiler changes.

Assume the selected slot exists and stays private to the worker. The
check follows the socket rejection and adoption paths but does not prove
which system errors select them. It assumes no hidden writes through
aliases or calls, correct context switches, and a truthful completion
flag. It does not derive admission numbers, task identity across reuse,
or the full schedule from IR. The [live probes](0203-worker-traces.md)
supply those observations for particular runs. A clear records a call
to `munmap` followed by a null store, even on an error. It gives no
guarantee that the kernel reclaimed the memory.

The compiler, hardware and sequentially consistent counter order remain
assumptions of ADR 0212. Aborts, crashes and eventual progress remain
outside the proof.

## Check

With the protocol dependencies prepared, run `cargo build --locked`,
`python3 -Bu tests/dispatch.py` and `python3 -Bu tests/dispatch_storage.py`.
The dispatch test recompiles 15 changes to the return paths that keep both
sequentially consistent increments of one. They include loops through
a single increment, skipped error returns, a wrong slot, an early return
and a reversed completion test. The last puts cleanup on the parked
branch. Lean rejects it with the original two-worker history.

The reuse test forces `accept` to fail once with `ENFILE`. Run the same
schedule with `SKIP_ROLLBACK`. All six frames give the same replies,
but the final count is one below the initial limit. The live replay
rejects that history independently of the IR check.
