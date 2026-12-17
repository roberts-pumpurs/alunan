# 0285. Lend records to workers at caller-chosen offsets

Accepted for macOS and Linux.

## Question

The [caller](../../tests/library/cut-workers.alu) stores `a|bb|ccc|` in
a twelve-byte allocation. When it reads five bytes from standard input,
which worker can change byte five? Can any worker change the spare `XYZ`?

```sh
rg -n 'second|WorkerCut|cutOnWorkers|data\[i\]' tests/library/cut-workers.alu
rg -n 'CutOnWorkers|cut.at|bytesMut' src/adr_0071_host_environments/parallel.alu
rg -n 'CutJob|job.cuts|run_cut|run_sized_group' src/adr_0039_native_backend/mod.rs src/adr_0071_host_environments/native.c
```

The cuts at 2 and 5 give workers zero, one and two the ranges
`[0, 2)`, `[2, 5)` and `[5, 9)`. Worker two sees byte five as its
byte zero. The parent reads `A|BB|CCC|` after the joins. The initialized
length excludes `XYZ`.

Follow the native wrapper to see why the checked call passes a count
to `worker`. The wrapper saves the shared cut list in `CutJob` and sends
the count and initialized bytes to `cut_workers`. Each `run_cut` reads
the adjacent boundaries and calls the named worker with its index and
a slice of the original allocation.

## Decision

Import `WorkerCut` and `cutOnWorkers` from `std::thread`.
`cutOnWorkers(&mut buffer, cuts, worker)` takes one exclusive
[loan](0237-split-worker-loan.md) and a shared `&[WorkerCut]`.
Each `WorkerCut { at: offset }` gives an absolute `usize` byte offset.
The provider adds the first boundary at zero and the last at `buffer.len()`.
An empty list assigns the whole buffer to one worker. Equal boundaries
give a worker an empty slice, including at either end. An empty buffer
accepts only zero offsets and still runs every worker.

The parent checks that the number of cuts is less than `Threads.count()`
before adding one for the worker count. It rejects a decreasing offset
or one past the initialized length. Any failure returns 2 before job
allocation or thread startup. Workers can read the validated list
until join because [Copy struct slices](0164-record-slices.md) have
immutable elements and the caller retains their storage.

A list literal fixes the number of cuts in source. A
[sequence](0380-typed-sequences.md) can grow as the caller finds record
boundaries. The [arena example](../../tests/library/cut-sequence.alu)
stores `x|y` before the cuts. The first cut can therefore start at an
unaligned address. Follow `cut_at` in the native provider to see the
copy into an aligned local before the worker reads the offset. Use
[partitionOnWorkers](0279-partition-worker-loan.md) for a runtime count
of balanced ranges and `splitOnWorkers` for one cut without a job table.

The checker requires `Threads`, `Stall` and the effects of the named,
unbound `fn(usize, &mut [u8]) -> Int` worker. The launcher checks
`ALUNAN_THREADS=all` before entry. The [group](0082-scoped-parallelism.md)
skips all callbacks on partial startup and joins every started thread.
Cancellation preserves writes. The parent returns the first nonzero
status in index order, or zero. A failed join aborts before the parent
can read or release the buffer.

## Checks

Run `cargo test --locked --test packages worker` and `sh tests/linux.sh`.
The [observer](../../tests/library/split-workers.c) held all three writes
at the original addresses until all arrived. The
[trace](../../tests/library/cut-workers.sh) recorded three starts, three
writes and three joins before the parent read and single release.
Both the reversed plan `[2, 1]` and the out-of-range plan `[2, 10]`
left the input intact with zero starts.
A failed third start produced two joins and zero writes. A failed final
join produced no parent read or release.

The [package tests](../../tests/packages.rs) also checked cuts at 257
and 259 in 260 bytes, three callbacks on an empty buffer, live aliases,
callback restrictions and missing bindings on both WASI targets and Thumb.
