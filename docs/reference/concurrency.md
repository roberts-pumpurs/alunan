# Scoped workers

```alu
fn mark(index: usize, data: &mut [u8]) -> Int {
    if data.len() == 0 { return 1; }
    let label = if index == 0 { b'A' } else { b'B' };
    data[0] = label;
    0
}
```

Run the [two-worker example](../../tests/library/cut-sequence.alu) on a native host with at least two available CPUs.

```sh
ALUNAN_THREADS=all alunan run tests/library/cut-sequence.alu
```

Expect status 0. The caller cuts `x|y` after the separator. Each worker changes byte zero in its own slice.
The parent checks for `A|B`. Remove the empty-slice guard and checking fails at `data[0]`.
## Schedule work without sockets

```alu
use runtime::{Tasks, Wakes, wake, hasWork, roundRobin};
use std::io::{ReadError, Stdin, Stdout, writeAllWhenReady};

handler Lines implements Tasks {
    fn wait(tasks: &mut Wakes) -> Result<usize, ReadError> needs Stdin {
        if hasWork(tasks) { return Ok(1); }
        let mut token = [0u8; 1];
        let n = Stdin.read(&mut token)?;
        if n > 0 {
            if token[0] != b'B' { discard wake(tasks, 0); }
            if token[0] != b'A' { discard wake(tasks, 1); }
        }
        Ok(n)
    }

    fn resume(slot: usize, budget: usize, tasks: &mut Wakes) -> Bool needs Stdout, Stall, Suspend {
        let bytes = if slot == 0 { b"A" } else { b"B" };
        match writeAllWhenReady(bytes) {
            Ok(_) => true,
            Err(_) => false,
        }
    }
}

fn main() -> Int needs Stdin, Stdout, Stall, Suspend {
    handle roundRobin(2, 1) with Lines
}
```

Use a compiler built from the same checkout as the [streams package](../../examples/runtime/tests/streams/src/main.alu).

```sh
cd examples/runtime/tests/streams
alunan explain --host --locked
alunan build --locked -o streams
printf xyz | ./streams
printf ABA | ./streams
```

The first run prints `ABBAAB`. Each byte starts a round. Slot 0 writes A and slot 1
writes B. The first slot rotates, so the rounds print AB, BA, AB.
The second run prints `ABA`. Each A or B wakes only the named slot.
EOF ends the loop. The host report lists only `Stdin.read` and
`Stdout.writeWhenReady` as bindings.

[roundRobin](../../examples/runtime/src/lib.alu) needs `Tasks, Stall`.
The handler supplies `Tasks` and brings its own effects to the call.
Remove `Suspend` from `main` and run `alunan check --locked` to see why
the handler's write matters.

### Implement a task source

```alu
if !wake(tasks, slot) { return false; }
```

A wake requests another turn. If three events arrive for one slot,
store the events in your handler. The scheduler records a single bit
for that slot. It calls `resume` at most once per slot in a round.

| Operation | Contract |
| --- | --- |
| `Tasks.wait(tasks)` | Check `hasWork(tasks)` before blocking. Wake the slots that can run. Return zero when finished. An error or a positive count without wakes stops the driver with status 2. |
| `wake(tasks, slot)` | Queue a turn. Returns false outside the configured range. |
| `Tasks.resume(slot, budget, tasks)` | Advance one ready task. Return true to continue or false to stop with status 2. |
| `cancel(tasks, slot)` | Clear the outstanding turn and any queued wake. The handler still owns cleanup and can wake the slot again. |

Use 1 to 32 slots and a positive budget. The driver snapshots pending
wakes before dispatch. A wake during `resume` goes into the next snapshot.
Even a self-wake just before returning survives. The [wake test](../../examples/runtime/tests/wakes/src/main.alu)
cancels slot 31, wakes slot 0 twice and later reuses slot 31.

### What the wake guarantees

Rust's [Waker](https://doc.rust-lang.org/std/task/struct.Waker.html)
allows notifications from another thread. Alunan lends the handler
a mutable wake set on one worker. It cannot retain that borrow after
the call. The native TCP provider checks readiness, timeouts and
budget yields during each poll. The scheduler checks up to 32 bits
but calls only ready slots. A blocking stdin read still holds the thread.

[Tokio's experience with starvation](https://tokio.rs/blog/2020-04-preemption)
illustrates why a busy task needs a budget even when its I/O never blocks.
The TCP provider enforces the I/O budget. Custom handlers must honor
their own budgets. CPU loops run until they return or yield.

## Wake another worker

```alu
use worker_notify::{token, notify};

fn signal(target: usize) -> Int needs Threads {
    let Ok(ticket) = token(target, 1, 1) else { return 7; };
    if !notify(move ticket) { return 7; }
    0
}
```

The [broadcast example](../../examples/broadcast/src/main.alu) calls this
pattern inside `parallel`. The receiver registers slot 1, generation 1.
Its `Tasks.wait` decides which incoming words turn into local wakes.

```alu
let word = receive();
if deliver(disabled, word, tasks) || deliver(enabled, word, tasks) {
    return Ok(1);
}
```

The [package](../../examples/worker-notify/README.md) implements addressing,
filtering and retirement in Alunan. Retiring a registration cancels queued
turns. Use a fresh generation before reusing its slot. A running task must
still cooperate with cancellation.

Under the threads grant, `Threads.post` queues a nonzero word. Posting
the same word again succeeds and shares the pending wake. A worker can
hold 256 distinct words. Keep the ticket if a post fails. The
[burst sender](../../examples/worker-notify/tests/burst/src/main.alu)
retries with a limit and checks for shutdown.

## Wait for a socket, a timer or another thread

```alu
let active = NetAccept.pollFor(1, 20u32)?;
if active > 0 && NetAccept.ready() != 0u32 {
    NetAccept.resume(0, 64);
}
let word = Threads.receiveWord(0u32);
```

The [driver](../../examples/task-group/tests/driver/src/main.alu)
waits up to 20 ms. A pending signal returns control immediately. A signal
that arrives during poll wakes the worker through a pipe. The poll leaves
the word queued. Pass zero to take it without waiting. The driver checks
`MonoNow.now()` to decide when the timer has expired.

Both waits cap each sleep at 100 ms so workers can observe shutdown.
Check `Threads.stopping()` between waits. The compiler rejects inbox
calls outside a parallel worker and inbox waits in connection callbacks.
Ordinary `NetAccept.poll` continues to wait for socket events alone.

## Join more than 32 tasks

```alu
let result = handle (handle group(1000, alloc) with Events(&mut turn))
    with Work(&mut calls, &mut releases);
```

The [task group](../../examples/task-group/README.md) allocates its
slots before calling either handler. The caller supplies the source of
wakes and the code that runs each child. Both are ordinary Alunan effects.
The TCP adapter still admits up to 32 simultaneous streams per worker.

```alu
if child.draining && !Children.drain(i) { drainFailed = true; }
if !Children.cleanup(i, Exit.Cancelled) { cleanupFailed = true; }
```

Return `Turn.Park` if cancellation can release a waiting task immediately.
Return `Turn.Drain` if the handler must finish or reconcile an operation
first. The [group loop](../../examples/task-group/src/lib.alu) calls both
methods in order even if draining fails. A failed child cancels its siblings.
The group returns only after each registered child has had a cleanup call.

## Choose a TCP scheduler

```alu
use runtime::serve;
use std::net::{withConnections, NetAccept, NetClose, NetReceive, NetSend};

fn main() -> Int needs NetAccept, NetClose, NetReceive, NetSend, Stall, Suspend {
    withConnections(serve, connection)
}
```

The [HTTP server](../../examples/issue-http/server/src/main.alu) imports
[an optional runtime package](../../examples/runtime/README.md).
The first argument selects which ready connection runs next. The second
handles one borrowed stream. When a read blocks, the driver can resume
another connection on the same thread.

`Suspend` tells callers that a call may yield. The TCP handler waits and resumes through `NetAccept.poll` and `NetAccept.resume`. The same `roundRobin` function drives both examples.
See [what can yield](../system-effects.md#what-can-yield).

The [WebSocket server](../../examples/websocket/src/bin/server.alu) also
uses `parallel` to run a driver per worker. You can use scoped workers
without importing the TCP scheduler.

## Check parallel search

```sh
(cd examples/search && alunan check --locked --bin parallel)
alunan check tests/library/cut-workers.alu
```

Both commands check without launching workers.
[Parallel search](../../examples/search/src/bin/parallel/batch.alu) lends `&mut jobs` to `splitOnWorkers`.
Every started worker has joined when the call returns, even on error. The caller can read or release `jobs`.

## What the checker proves

```alu
let status = cutOnWorkers(&mut data, cuts.items(), mark);
if status != 0 { status } else if equal(data.bytes(), b"A|B") { 0 } else { 1 }
```

[Worker groups](../../src/adr_0071_host_environments/parallel.alu) require an [exclusive loan](ownership.md#loans-and-last-use). Take a fresh view after join.
Keeping a view across the call conflicts with `&mut data`.

Pass a named, unbound `fn(usize, &mut [u8]) -> Int`. Workers receive an index and initialized bytes, with no buffer header or allocator.
The caller needs `Threads`, `Stall` and the worker's effects.
[Callback checks](../../src/adr_0071_host_environments/mod.rs) reject captures, escaping raises, shared handlers and nested groups, even through helpers.

Try these [edits](../../tests/conformance/concurrency/checker.py).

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

```alu
let cuts = &[WorkerCut { at: 2 }, WorkerCut { at: second }];
let status = cutOnWorkers(&mut buffer, cuts, worker);
```

The [record caller](../../tests/library/cut-workers.alu) sets `second` to the byte count from one stdin read.
For five bytes the workers get `a|`, `bb|` and `ccc|`.
Runtime checks keep ranges disjoint inside the original allocation and exclude spare capacity.

| Call | Ranges in worker index order |
| --- | --- |
| [`splitOnWorkers(&mut buffer, at, worker)`](../adr/0237-split-worker-loan.md) | Two workers get `[0, at)` and `[at, len)`. Require `at <= len`. |
| [`partitionOnWorkers(&mut buffer, n, worker)`](../adr/0279-partition-worker-loan.md) | Require `n > 0`. Each worker gets `len / n` bytes. The first `len % n` workers each get one more. |
| [`cutOnWorkers(&mut buffer, cuts, worker)`](../adr/0285-worker-cuts.md) | Each `WorkerCut.at` gives an absolute offset. Require nondecreasing offsets at most `len`. Add boundaries at zero and `len`. Each adjacent pair gives one worker its range. |

No cuts give one worker the whole buffer. Equal boundaries give empty slices.
All workers run after successful startup. [Invalid second cuts](../../tests/library/cut-workers.sh) of 1 and 10 leave the buffer intact.

## Launch, cancellation and join

```sh
printf 12345 | ALUNAN_THREADS=all alunan run tests/library/cut-workers.alu
```

With three CPUs and a five-byte read, expect status 17. Workers print their own slices in any order. The parent writes `A|BB|CCC|` last.

| Event | Result |
| --- | --- |
| [Launcher](../../src/adr_0071_host_environments/launch.c) sees a missing grant or `one` | Status 2 before `main`, even for a one-worker partition. |
| Invalid plan, too few CPUs or failed job allocation | Status 2 without starting threads. |
| One start fails | The [provider](../../src/adr_0071_host_environments/native.c) skips every callback, joins started threads and returns 2. |
| All start | First nonzero result by worker index, otherwise zero. A worker can return 2 after changing bytes. |
| Join fails | Abort before the caller can read or release the buffer. |

`Threads.count()` counts online CPUs on macOS and the calling thread's affinity mask on Linux.

```alu
if Threads.stopping() { return 9; }
```

A nonzero worker result, SIGINT or SIGTERM sets the process stop flag.
Workers choose when to poll and return. A blocked worker can delay join indefinitely.
Completed writes remain visible.

## What the caller decides

```sh
printf 123 | ALUNAN_THREADS=all alunan run tests/library/cut-workers.alu
```

Cuts at 2 and 3 split a record. The parent writes `A|BC|CCC|`. Status remains 17.
[Search](../adr/0333-parallel-search.md) uses `lineBreak` to keep lines whole and `appendJob` to copy the pattern.
After join, `matchBatch` discards failed or cancelled batches.
[`writeBatch`](../../examples/search/src/bin/parallel/main.alu) reads flags in input order.

## Run the cases

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/concurrency/run.py
```

The [suite](../../tests/conformance/concurrency/run.py) needs [native tools](../../tests/conformance/README.md).
It compares [JSON labels](../adr/0700-check-diagnostics.md) and [native outcomes](../../tests/conformance/concurrency/native.py).
An [observer](../../tests/library/split-workers.c) forwards only parent output and checks slice addresses, lengths, parent identity and spare bytes `XYZ`.

| Case | Exit | Parent bytes | Starts | Reported joins | Buffer releases |
| --- | ---: | --- | ---: | ---: | ---: |
| Missing grant | 2 | None | 0 | 0 | 0 |
| One CPU | 2 | `a\|bb\|ccc\|` | 0 | 0 | 1 |
| Third start refused | 2 | `a\|bb\|ccc\|` | 2 | 2 | 1 |
| Final join reports an error | 86 | None | 3 | 2 | 0 |
| SIGTERM during a worker write | 9 | `A\|BB\|CCC\|` | 3 | 3 | 1 |
| Original | 17 | `A\|BB\|CCC\|` | 3 | 3 | 1 |
| Worker writes `X` after reporting its slice | 17 | `X\|XB\|XCC\|` | 3 | 3 | 1 |

The probe injects failure after the last real join and maps SIGABRT to 86.
Its SIGTERM barrier ensures every worker edits before polling. Other schedules can leave different bytes.

[`alunan run`](../../src/adr_0058_tooling_defaults.rs) uses native execution for threads.
[Both WASI targets and Thumb](../../tests/packages.rs) lack a `Threads` binding.

[Language reference](README.md) · [ADR 1204](../adr/1204-worker-conformance.md)
