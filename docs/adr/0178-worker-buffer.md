# 0178. Consume a buffer in a joined worker scope

Accepted for macOS and Linux.

## Question

Who frees the [message](../../tests/library/consume-worker.alu) if
a worker gets SIGTERM while writing its contents?

```sh
rg -n 'consumeOnWorker|move buffer|stopping' tests/library/consume-worker.alu
rg -n 'ConsumeOnWorker|defer' src/adr_0071_host_environments/parallel.alu
rg -n 'ByteJob|consume_worker|pthread_join' src/adr_{0039_native_backend/mod.rs,0071_host_environments/native.c}
```

The [Alunan scope](../../src/adr_0071_host_environments/parallel.alu)
consumes the owner and registers its release. Follow the [native
adapter](../../src/adr_0071_host_environments/native.c) to see where
the callback runs. The compiler wraps the callback and emits the same
deferred release as for an ordinary call.

## Decision

Call `std::thread::consumeOnWorker(move buffer, alloc, worker)`. It
requires Threads, Stall, Free for the same allocator and the worker's
effects. The launcher grants `ALUNAN_THREADS=one` or `all`. A reachable
[parallel](0082-scoped-parallelism.md) group still requires `all`.

The parent keeps the allocator and the buffer header. A single worker
receives a read-only Bytes loan into the original storage. Require a
named, unbound function returning Int. Apply the same effect and nesting
checks as for parallel. Reject a caller that keeps a live byte view or
uses the moved buffer. The parent cannot run application code during
the join. This limits parallelism to work the worker can do on its own.

SIGINT and SIGTERM set the stop flag. The worker must check
`Threads.stopping()` and return. A callback that blocks can hold the
join indefinitely. On return the parent joins, frees the buffer once
and returns the worker's status. Failure to start returns 2 after
cleanup. A callback may also return 2. If a join itself fails, abort
because the worker could still be reading the allocation.

## Checks

Run `cargo test --locked consume_on_worker` and `sh tests/linux.sh`.
The [fixture](../../tests/library/consume-worker.c) checks the address
and thread at write and release. The [trace](../../tests/library/consume-worker.sh)
must show allocation, worker write, join and parent release in order
on success and cancellation. Failed startup must show only allocation
and release. Missing permission must prevent allocation altogether.
