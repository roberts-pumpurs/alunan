# Scoped workers

This chapter of the [Alunan language reference v1](README.md) covers
buffer ownership and worker groups on native macOS and Linux.
The compiler remains experimental. [ADR 1204](../adr/1204-worker-conformance.md)
traces the loan through the native provider.

## Check parallel search

Run these commands from the repository root with `alunan` on your path.

```sh
(cd examples/search && alunan check --locked --bin parallel)
alunan check tests/library/cut-workers.alu
```

Both checks exit 0 without output. Neither starts a worker.
In [parallel search](../../examples/search/src/bin/parallel/batch.alu),
`matchBatch` passes `&mut jobs` to `splitOnWorkers`. The caller still
owns `jobs`. When the call returns, every started thread has joined.
The caller can read `jobs.bytes()` and its deferred release can free
the buffer, even if the group returned an error.

## What the checker proves

In [`std::thread`](../../src/adr_0071_host_environments/parallel.alu),
`splitOnWorkers`, `partitionOnWorkers` and `cutOnWorkers` each take one
[exclusive loan](ownership.md#loans-and-last-use) of a `Buffer<A>`.
Finish using any view from `buffer.bytes()` before the
call. Using that view after the call conflicts with `&mut buffer`.
Take a fresh view after the call instead.

Supply a named, unbound `fn(usize, &mut [u8]) -> Int`. The arguments
are the worker index and its own slice of initialized bytes. The worker
must prove each access in bounds, even for an empty slice. It receives
neither the buffer header nor the allocator. The caller must declare
`Threads`, `Stall` and the worker's effects. The worker cannot raise
an error out of the scope. The [callback check](../../src/adr_0071_host_environments/mod.rs)
rejects captures, shared user handlers and nested worker groups,
including calls through helpers.

The [checker cases](../../tests/conformance/concurrency/checker.py)
locate the error in each rejected edit.

| Accepted | Rejected edit | Error at |
| --- | --- | --- |
| [`mark`](../../tests/library/cut-sequence.alu) returns early for an empty slice. | Remove that guard. | `data[0]` |
| `main` uses `data.bytes()` to find cuts and takes a fresh view after join. It can also clear the buffer on failure. | Read the saved view after join. | `cutOnWorkers(&mut data, cuts.items(), mark)` |
| Pass `mark` directly. | Bind an extra byte argument with `bind(mark, b'A')`. | The group call |
| Each [`parallel`](../adr/0082-scoped-parallelism.md) worker installs its own `Local` handler. | Install one handler around the group. | `parallel(worker)` |
| The handler copies byte 0 into byte 1. | Use byte 0 as both source and destination. | `&mut state[0..1]` |
| [`consumeOnWorker`](../../tests/library/consume-worker.alu) takes `move buffer`. | Read the moved buffer after join. | `buffer.bytes()` |

[`consumeOnWorker`](../adr/0178-worker-buffer.md) takes ownership,
lends one worker read-only bytes and releases the buffer in the scope.
[`mutateOnWorker`](../adr/0213-mutable-worker-loan.md) takes an exclusive
loan and leaves cleanup to the caller. Either single-worker operation
accepts `ALUNAN_THREADS=one` or `all` if no group needs `all`.

## How the group divides the buffer

For initialized length `len`, each range includes its start and excludes
its end. Each worker indexes its slice from zero. The library and
provider check the plan at runtime. The provider constructs disjoint
slices in the original allocation. Spare capacity stays outside every slice.

| Call | Ranges in worker index order |
| --- | --- |
| [`splitOnWorkers(&mut buffer, at, worker)`](../adr/0237-split-worker-loan.md) | Two workers get `[0, at)` and `[at, len)`. Require `at <= len`. |
| [`partitionOnWorkers(&mut buffer, n, worker)`](../adr/0279-partition-worker-loan.md) | Require `n > 0`. Each worker gets `len / n` bytes. The first `len % n` workers each get one more. |
| [`cutOnWorkers(&mut buffer, cuts, worker)`](../adr/0285-worker-cuts.md) | Each `WorkerCut.at` gives an absolute offset. Require nondecreasing offsets at most `len`. Add boundaries at zero and `len`. Each adjacent pair gives one worker its range. |

An empty cut list gives one worker the whole buffer. Equal boundaries
give a worker an empty slice. All workers run if startup succeeds.
The [record caller](../../tests/library/cut-workers.alu) takes the second
cut from the number of bytes read on stdin. With five bytes, the cuts
at 2 and 5 divide `a|bb|ccc|` into `a|`, `bb|` and `ccc|`. Worker 2
can change byte 5. Worker 1 cannot. The [invalid plans](../../tests/library/cut-workers.sh)
use a second cut of 1 or 10. Both leave the input intact.

## Launch, cancellation and join

The [launcher](../../src/adr_0071_host_environments/launch.c) requires
`ALUNAN_THREADS=all` before entry for any of these groups, even a
one-worker partition. A missing grant or `one` gives exit status 2
before `main`. The group size must fit `Threads.count()`, which counts
online CPUs on macOS and CPUs in the calling thread's affinity mask
on Linux.

* An invalid plan, insufficient CPUs or failed job allocation returns
  2 without starting threads.
* The [provider](../../src/adr_0071_host_environments/native.c) holds
  every callback until all starts succeed. If a start fails, it skips
  every callback, joins the threads it started and returns 2.
* After a full launch, the group returns the first nonzero result in
  worker index order, or zero if all succeed. A callback can itself
  return 2. That status alone cannot establish that the buffer is unchanged.
* A failed join aborts the process before the caller can read or release
  storage that a worker might still use.

A nonzero worker result, SIGINT or SIGTERM sets the process stop flag.
Workers must poll `Threads.stopping()` and return to cooperate.
A blocked worker can delay the join indefinitely. Cancellation leaves
completed writes in place. The callback chooses its return value.

## What the caller decides

A valid cut can split a record. With three bytes on stdin, the same
caller uses cuts at 2 and 3. The parent reads `A|BC|CCC|` instead of
`A|BB|CCC|`. With three workers and no interruption, both runs return
17. The checker has no rule about `|`.

[Search](../adr/0333-parallel-search.md) chooses a line boundary with
`lineBreak` and copies the pattern into each job with `appendJob`.
The worker writes one flag per line. After join, `matchBatch` discards
a failed or cancelled batch. On success it reads the left flags before
the right flags. [`writeBatch`](../../examples/search/src/bin/parallel/main.alu)
pairs them with the original lines in input order. The group gives no
such ordering to writes that workers make directly to stdout.

## Run the cases

Set `ALUNAN` to an absolute compiler path. Run the
[concurrency suite](../../tests/conformance/concurrency/run.py) with
Python 3 and the [native build tools](../../tests/conformance/README.md).

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -B tests/conformance/concurrency/run.py
```

Each command has a 120-second limit. The runner keeps the sources,
binaries, home directory and caches in temporary directories.
The checker cases compare the
complete [JSON diagnostic](../adr/0700-check-diagnostics.md), including
the path and UTF-8 byte range of each label.

The [native cases](../../tests/conformance/concurrency/native.py)
compile the record caller with an [observer](../../tests/library/split-workers.c)
that intercepts worker writes and forwards only the parent's bytes to
stdout. In an ordinary build, the workers also write to stdout.
The probe checks each slice address and length, the three spare bytes
`XYZ` at release and the parent thread's identity.

| Case | Exit | Parent bytes | Starts | Reported joins | Buffer releases |
| --- | ---: | --- | ---: | ---: | ---: |
| Missing grant | 2 | None | 0 | 0 | 0 |
| One CPU | 2 | `a\|bb\|ccc\|` | 0 | 0 | 1 |
| Third start refused | 2 | `a\|bb\|ccc\|` | 2 | 2 | 1 |
| Final join reports an error | 86 | None | 3 | 2 | 0 |
| SIGTERM during a worker write | 9 | `A\|BB\|CCC\|` | 3 | 3 | 1 |
| Original | 17 | `A\|BB\|CCC\|` | 3 | 3 | 1 |
| Worker writes `X` after reporting its slice | 17 | `X\|XB\|XCC\|` | 3 | 3 | 1 |

The probe injects the join error after the last real join and maps
SIGABRT to 86. The cancellation case raises SIGTERM before any worker
can leave its write. All three have edited their slices when they
check the flag. Other schedules can leave different bytes.

[`alunan run`](../../src/adr_0058_tooling_defaults.rs) selects native
execution for this service. There is no independent interpreter run.
The [target checks](../../tests/packages.rs) reject the record caller
on `wasm32-wasip2`, `wasm32-wasip3` and `thumbv6m-none-eabi` because
these targets lack a `Threads` binding.
