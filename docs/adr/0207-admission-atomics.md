# 0207. Check the compiler's admission counter operations

Accepted for [native worker traces](0203-worker-traces.md).

## Question

Could the WebSocket server use relaxed ordering on a failed
compare-exchange and still pass the two-worker replay in ADR 0203?

```sh
rg -n 'admission_slots|reserve_admission' src/adr_0071_host_environments/network.c
rg -n 'native_compiler|atomics|cmpxchg' tests/admission_ir.py
rg -n 'compiled_mutations|nativeCode|withCode' tests/dispatch.py
rg -n 'requiredAtomics|counterAgrees|capacity' verification/{Admission,Scheduler}.lean
```

Yes. Both workers can read the same initial capacity. One reserves a
slot. The other can observe the new count on failure with either
ordering. Follow the failed comparison back to the loop condition.
The worker uses the count returned by that comparison on its next
attempt. The trace records the value but cannot identify its ordering.

## Decision

Compile the server from `alunan dump-c --locked --bin server` before
adding probes. Use the [native compiler and flags](../../src/adr_0040_compiler_distribution.rs)
with `-S -emit-llvm` to inspect optimized LLVM IR. The
[extractor](../../tests/admission_ir.py) accounts for every direct
reference to the internal, zero-initialized 64-bit `admission_slots`.

| Site | Required operation |
| --- | --- |
| Successful listen | Store the capacity selected before `listen`. |
| Listener poll | Load and compare with zero. |
| Reservation | Load the first expected count. |
| Weak compare-exchange | For a positive expectation, propose that value minus one. On success proceed to `accept`. On failure feed the observed value back to the loop. |
| Failed setup | Fetch-add one on the negative descriptor branch. |
| Retirement | Fetch-add one after `munmap` in the same block. |

[Lean](../../verification/Admission.lean) requires `seq_cst` at all
six sites, including both outcomes of the compare-exchange. The
[scheduler](../../verification/Scheduler.lean) checks the extracted
orders and deltas for each recorded execution. Start at the measured
limit. Each recorded old value must equal the last write in the
proposed order. Loads and failed attempts leave that value unchanged.
For every prefix, `counterAgrees` and `Certified.capacity` show that
the emitted deltas give the same free count as the slot replay and
that the count fits a signed 64-bit integer.

## Scope

The poll load has no probe and contributes no write. The final probe
load runs only in the instrumented build. The check trusts the probes,
the measured limit, the IR parser and the assignment of sites to
events. Follow the compiler flags and the extracted instructions when
updating either backend. A different block layout can require an
extractor change even when the operations agree.

This checks one counter in a proposed order for the observed runs.
We rely on the C memory model for the rules of sequential consistency
and on the compiler and hardware to implement them. We do not prove
that the proposed order extends to all atomics, that the two builds
have the same executions or that every schedule preserves capacity.

## Check

After preparing the Lean dependencies, run `cargo build --locked` and
`python3 -Bu tests/dispatch.py`. The test recompiles thirteen changes
to the uninstrumented server. Reject a shifted initial capacity and
each missing return during extraction. Keep the two-worker trace fixed
and reject weaker orders, a decrement of two and an increment of two
at either return in Lean. Check rollback even when this particular
trace never takes that branch.
