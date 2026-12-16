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
counts CPUs in the calling thread’s affinity mask. On Darwin it counts
online CPUs. For N CPUs it starts N workers. Each receives a
different index in 0 through N minus one and the same count N. Reject
counts outside 1 through 1024. The operating system schedules workers.
This guarantees neither core affinity nor simultaneous CPU occupancy.

The [checker](../../src/adr_0071_host_environments/mod.rs) accepts a
named function with two usize inputs, an Int result and no escaping
raise. It permits Stall, Suspend, Stdout and the admitted thread-safe services.
Reject forwarded callbacks of unknown origin and user effects crossing
this boundary. Reject nested parallel groups, including calls through
helpers. A worker can install a local handler. No application
loan, owner or allocator crosses threads. This rule excludes even a
read-only handler that might be safe to share. Relax it only when the
type of a handler records its sharing guarantees.

The [provider](../../src/adr_0071_host_environments/native.c) publishes
initialized job records through an atomic start gate. If any start fails,
cancel the gate and join the workers already created. No callback runs.
Each worker owns its stack, large array storage and stream slots. The
parent reads results after joining every worker. Return the first nonzero
status in index order. A nonzero result requests cooperative shutdown.
A worker that never checks for shutdown can still block the join.

Run `cargo test --locked scoped_workers` to test grant refusal, callback
count and the captured-state rejection. The [live test](../../examples/websocket/verify.py)
also checks the native thread count during service.
