# 0082. Join workers before returning to the caller

Status: Accepted for the prototype

## Question

Can two WebSocket workers mutate the same handler state?

```sh
rg -n 'parallel\(|fn worker|handler Echo' examples/websocket
rg -n 'trusted\(|worker cannot share|pthread_(create|join)' src/adr_0071_host_environments
```

[The server](../../examples/websocket/src/bin/server.alu) installs Echo
inside each worker. A reader also has to follow the callback's declared
effects. An enclosing handler could carry a mutable loan even when the
callback has only integer arguments.

## Decision

Import `parallel` and `Threads` from `std::thread`. A call requires
Threads and the effects of the named worker. The launcher must grant
`ALUNAN_THREADS=all` before application entry. On Linux the provider
counts CPUs in the calling thread's affinity mask. On Darwin it counts
online CPUs. For N CPUs it starts N workers. Each receives a
distinct index in 0 through N minus one and the same count N. The
operating system chooses which CPU runs each worker and when.

On Linux, two allowed CPUs can have IDs 0 and 2048. The kernel can
reject a 1024-bit mask even though the count fits. On EINVAL the
provider doubles the mask width and retries. It frees each temporary
mask before returning or retrying. Linux callers of `Threads.count()`
cannot promise `forbids Alloc` or `forbids Free`. A failed query returns
zero. A parallel group needs a positive count.

The [checker](../../src/adr_0071_host_environments/mod.rs) accepts a
named function with two usize inputs, an Int result and no escaping
raise. It permits Stall, Suspend, Stdout and the admitted thread-safe services.
Reject forwarded callbacks of unknown origin and user effects crossing
this boundary. Reject nested parallel groups, including calls through
helpers. A worker can install a local handler. No application
loan, owner or allocator crosses threads through `parallel`. A separate
[worker scope](0178-worker-buffer.md) lends one immutable payload. This rule excludes even a
read-only handler that might be safe to share. Relax it only when the
type of a handler records its sharing guarantees.

The [provider](../../src/adr_0071_host_environments/native.c) reserves
one job record per worker and asks for an 8 MiB stack per thread.
The launcher holds a mutex while starting the group. Workers wait
on that mutex and release it before invoking application code. If any
start fails, the launcher opens the gate with `ready` false. It joins
the workers already created. No callback runs. Count, storage and
startup failures return 2.

Each worker owns its stack, large array storage and stream slots.
A nonzero result requests cooperative shutdown. A worker that never
checks for shutdown can still block the join. The parent reads each
result after joining its worker and returns the first nonzero status
in index order. It frees the table after the final join.

## Checks

Can a worker run before the last thread starts? Search for
`gate.ready`, `run_job` and `pthread_join` in the provider. Follow
the [fault fixture](../../tests/library/worker-launch.c) to distinguish
starting a native thread from entering the [Alunan callback](../../tests/library/worker-launch.alu).

Run `cargo test --locked --test packages` on macOS and
`sh tests/linux.sh` for both Linux targets. The fixture supplies two
CPUs and checks both callbacks and the selected status. It also reports
1025 CPUs and refuses the third start. The trace must show two starts,
two joins and one table release, with no callback output. Refusing the
table allocation must leave both traces empty. The [WebSocket
test](../../examples/websocket/verify.py) checks the real thread count
during service.

Does each worker handle a connection? Search for `worker_storage`
in the test and `together` in the [test provider](../../examples/websocket/shutdown.c).
The provider pauses a worker inside the send of an echo. The test
opens the next socket only after that worker has stopped. With N
workers paused, the test releases them and checks every reply. This
shows that N workers entered the echo path concurrently. CPU placement
and scheduling still belong to the operating system.
