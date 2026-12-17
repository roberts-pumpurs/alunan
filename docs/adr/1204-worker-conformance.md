# 1204. Check the bytes the caller sees after join

## Can the parent read a partly edited record if the third start fails?

```sh
rg -n 'WorkerCut|cutOnWorkers|Stdout.write|Buffer.free' tests/library/cut-workers.alu
rg -n 'CutOnWorkers|cut.at|bytesMut' src/adr_0071_host_environments/parallel.alu
rg -n 'CutJob|job.cuts|run_cut|gate.ready|pthread_join' src/adr_0039_native_backend/mod.rs src/adr_0071_host_environments/native.c
```

No. In the [record caller](../../tests/library/cut-workers.alu), five
input bytes select cuts at 2 and 5. The [checked library](../../src/adr_0071_host_environments/parallel.alu)
validates both offsets. Its last line appears to call the worker
once with the count and the entire initialized slice.

Follow `job.cuts` in the [native backend](../../src/adr_0039_native_backend/mod.rs).
The backend saves the named callback and substitutes `cut_workers`
at that call. In the [provider](../../src/adr_0071_host_environments/native.c),
`run_group` sets `gate.ready` only if all three starts succeed.
On a failed third start, both threads leave `run_job` without calling
`run_cut`. After two joins, the caller prints `a|bb|ccc|` and frees
the buffer once. A failed join instead aborts before either operation.

## Decision

Pair the [scoped worker rules](../reference/concurrency.md) with a
[checker corpus](../../tests/conformance/concurrency/checker.py) and
a [native probe](../../tests/conformance/concurrency/native.py).
Use the checker to locate a conflicting loan. Use the probe to observe
when the parent regains access to the actual allocation.

```sh
rg -n 'fn use_at|invalidate borrowed' src/adr_0060_loan_analysis.rs
rg -n 'unbound callback|worker cannot share|worker cannot start' src/adr_0071_host_environments/mod.rs
rg -n 'matchBatch|lineBreak|appendJob|splitOnWorkers|jobs.bytes|writeBatch' examples/search/src/bin/parallel
```

The [loan check](../../src/adr_0060_loan_analysis.rs) sees one exclusive
borrow. The [callback check](../../src/adr_0071_host_environments/mod.rs)
inspects captures, effects and reachable calls. Neither check computes
the byte ranges for a particular input. Follow `run_cut` to see why
one range ends where the next begins.

[Parallel search](../../examples/search/src/bin/parallel/batch.alu)
needs a stronger property. Each job must contain the pattern and whole
lines. Follow `lineBreak` to the input offset and `appendJob` to the
separate split point in `jobs`. Reading only `splitOnWorkers` misses
the extra bytes for the pattern and newline. The [search tests](0333-parallel-search.md)
already vary worker completion order. Keep those application checks
separate from the buffer contract.

## Can every worker report the right bytes and still leave a wrong answer?

```sh
rg -n 'mutant|joined|FAIL_THIRD|CANCEL' tests/conformance/concurrency/native.py
rg -n 'observe|arrived|joined|release_block|FAIL_JOIN' tests/library/split-workers.c
```

Yes. The mutant writes `X` to the first byte of each nonempty slice
after reporting the slice. The [observer](../../tests/library/split-workers.c)
sees the expected addresses, lengths and contents at all three writes.
The original and mutant both return 17 and have identical join and
release traces. Only the parent's bytes distinguish `A|BB|CCC|` from
`X|XB|XCC|`. Compare those bytes with fixed expectations independent
of the generated code.

In the trace `at+++wwwjjjdpr`, `a` and `t` mark the buffer and job
table allocations. Each `+` marks a start, `w` a worker write and `j`
a join. The parent frees the table at `d`, writes the buffer at `p`
and frees it at `r`. A failed third start gives `at++jjdpr`.

Reusing the observer fixes the CPU count and holds all three workers
in their writes until every slice arrives. That makes cancellation
reproducible. It also ties the probe to the allocation sizes and C calls
it intercepts. The probe checks one schedule at those observation points.
It cannot establish the absence of transient writes or guarantee progress
on a blocked stream.
