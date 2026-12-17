# 0279. Divide one buffer loan among a chosen number of workers

Accepted for macOS and Linux.

## Question

The [caller](../../tests/library/partition-workers.alu) reads three
bytes from standard input and lends a buffer with five initialized
bytes. Which worker can change byte two? Can any worker touch the
three spare bytes?

```sh
rg -n 'count|partitionOnWorkers|data\[i\]' tests/library/partition-workers.alu
rg -n 'PartitionOnWorkers|PartitionJob|bytesMut' src/adr_0071_host_environments/parallel.alu src/adr_0039_native_backend/mod.rs src/adr_0036_compiler_architecture/lower.rs
rg -n 'partition_workers|run_partition|run_sized_group|run_group' src/adr_0071_host_environments/native.c
```

Indices start at zero. Worker one gets bytes two and three. The
parent reads `AABBC` after all three workers join. No worker gets
spare capacity.

The call shows the worker count. To find the boundaries, follow
the callback wrapper in the native backend. The checked declaration
passes the count and initialized bytes to the provider. The provider
calls the worker with its index and a slice of the original storage.

## Decision

Import `partitionOnWorkers` from `std::thread`. A call to
`partitionOnWorkers(&mut buffer, count, worker)` takes the same
[exclusive loan](0237-split-worker-loan.md) as `splitOnWorkers`.
Require `Threads`, `Stall` and the effects of a named, unbound
`fn(usize, &mut [u8]) -> Int`. The [worker rules](0082-scoped-parallelism.md)
exclude escaping raises, shared handlers and nested groups.
The caller keeps the owner and allocator.

Require `ALUNAN_THREADS=all` before entry, even for one worker.
Return 2 without starting threads if the count is zero or exceeds
`Threads.count()`. The checked call to `Threads.count()` exposes
the CPU query in `alunan explain --host`.

For length `len` and count `n`, let `q = len / n` and `r = len % n`.
Worker `i` starts at `i * q + min(i, r)`. It gets `q` bytes plus
one if `i < r`. The first start is zero. Each next start equals
the previous end. The final end is `n * q + r = len`, so every
offset fits in `usize`. Each worker indexes its slice from zero.
When there are more workers than bytes, the remaining workers
each receive an empty slice at the end.

Callers choose the count. The provider computes all boundaries
without a list of cuts or a check for overlaps. Keep `splitOnWorkers`
for callers that need a specific cut between two workers.

The provider uses the same job table and startup gate as `parallel`.
If allocation or startup fails, the provider skips all callbacks,
joins any started threads and returns 2. A nonzero result,
SIGINT or SIGTERM requests cooperative shutdown. The parent waits
for every join and returns the first nonzero result in index order,
or zero. Completed writes remain visible. A worker can block the
parent indefinitely. A failed join aborts before the parent can
read or release the buffer.

## Checks

Run `cargo test --locked --test packages worker` and `sh tests/linux.sh`.
The [observer](../../tests/library/split-workers.c) checks addresses,
lengths and contents while all callbacks are in their writes. It
checks the spare bytes when the parent frees the allocation.
The [script](../../tests/library/partition-workers.sh) requests one,
three and six workers. It also checks invalid counts, cancellation,
a failed allocation, a failed third start and a failed final join.
The [compiler tests](../../tests/packages.rs) also check
an empty buffer, live aliases, slice bounds and callback restrictions.
