# 0237. Split one buffer loan between two joined workers

Accepted for macOS and Linux.

## Question

The [caller](../../tests/library/split-workers.alu) has five bytes in
an eight-byte allocation. If it splits at two, can the left worker
change byte two? What does the parent print if the second start fails?

```sh
rg -n 'splitOnWorkers|data\[i\]|write|defer' tests/library/split-workers.alu
rg -n 'SplitOnWorkers|SplitJob|bytesMut' src/adr_0071_host_environments/parallel.alu src/adr_0039_native_backend/mod.rs src/adr_0036_compiler_architecture/lower.rs
rg -n 'split_workers|run_part|run_group|gate.ready|pthread_join' src/adr_0071_host_environments/native.c
```

The left worker can write only bytes zero and one. The right worker
starts at byte two. The parent prints `LLRRR` after both joins, or
`abcde` if the second start fails. Follow the callback wrapper in the
native backend. The checked declaration passes the split point and
the whole initialized slice to the provider. Only the provider turns
those arguments into the index and slice each worker receives.

## Decision

Import `splitOnWorkers` from `std::thread`. A call to
`splitOnWorkers(&mut buffer, at, worker)` takes the same exclusive
[loan](0213-mutable-worker-loan.md) as `mutateOnWorker`. Require
`Threads`, `Stall` and the effects of a named, unbound worker of type
`fn(usize, &mut [u8]) -> Int`. Apply the [parallel group](0082-scoped-parallelism.md)
rules for effects, raises and nesting. A live alias across the call
conflicts with the loan. The parent keeps the owner and allocator.

Require `ALUNAN_THREADS=all` before application entry. Return 2 without
starting a worker if `Threads.count()` reports fewer than two CPUs or
`at` exceeds the initialized length. The count query remains visible
to the checker because Linux may allocate a larger affinity mask.

Use one split point so callers cannot specify overlapping ranges.
Worker zero gets `[0, at)` and worker one gets `[at, len)`. Both run
even when either range is empty. Each worker indexes its slice from
zero. The parent stores the two job records on its stack. Both slices
point into the original storage. Neither exposes spare capacity.

The [provider](../../src/adr_0071_host_environments/native.c) holds
both callbacks until both starts succeed. On startup failure it skips
both callbacks, joins any started thread and returns 2. A nonzero
worker status, SIGINT or SIGTERM sets the cooperative stop flag.
The scope waits for both workers and returns the first nonzero status
in index order, or zero. A worker that never returns can block the
parent indefinitely. Cancellation leaves completed writes in place.

Only after the joins can the parent read the buffer or release it
through its original allocator. A failed join aborts the process
before parent code or deferred cleanup can run.

## Checks

Run `cargo test --locked --test packages worker` and `sh tests/linux.sh`.
The [observer](../../tests/library/split-workers.c) holds the first write
until the other worker enters its own write. It checks both addresses
and lengths and the three spare bytes at release. The
[trace](../../tests/library/split-workers.sh) checks two starts, two
writes, two joins, one parent read and one release. It also checks
missing grants, one CPU, cancellation, a failed second start and a
failed second join. The [compiler tests](../../tests/packages.rs)
cover empty ranges, a split inside spare capacity, live aliases,
out-of-bounds writes and callback restrictions.
