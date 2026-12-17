# 0213. Lend a buffer to one worker until join

Accepted for macOS and Linux.

## Question

If SIGTERM arrives after the worker changes the first byte of `sent`,
what does the parent print and who frees the buffer?

```sh
rg -n 'mutateOnWorker|stopping|write|defer' tests/library/mutate-worker.alu
rg -n 'MutateOnWorker|bytesMut' src/adr_0071_host_environments/parallel.alu src/adr_0036_compiler_architecture/lower.rs
rg -n 'MutableByteJob|start_and_join|pthread_join' src/adr_0071_host_environments/native.c
```

The [worker](../../tests/library/mutate-worker.alu) changes `sent` to
`went` before it checks for cancellation. If it sees the stop flag, it
returns 9. The parent prints `went` and runs its deferred release.
Follow the [callback wrapper](../../src/adr_0039_native_backend/mod.rs)
to see why the parent waits. The Alunan call alone does not show where
the native thread starts or joins.

## Decision

Call `std::thread::mutateOnWorker(&mut buffer, worker)`. Require
`Threads`, `Stall` and the worker's effects. Grant `ALUNAN_THREADS=one`
or `all`. A reachable [parallel group](0082-scoped-parallelism.md)
still requires `all`.

The parent lends a `Buffer<A>` and keeps its allocator and cleanup
obligation. A live view across the call conflicts with the exclusive
loan. Only the toolchain scope can project the initialized bytes as
`&mut [u8]`. The worker gets the original address and length. It cannot
change the header, access spare capacity or free the buffer.

Require a named, unbound function that returns `Int`. Apply the same
effect and nesting checks as [consumeOnWorker](0178-worker-buffer.md).
That operation still consumes the owner and lends read-only bytes.

The parent runs no application code until the worker joins. The parent
then sees all writes and receives the worker's status. Cancellation is
cooperative. A worker that never returns can hold the join indefinitely.
If startup fails, the parent gets 2 and the unchanged buffer. If join
fails, abort because the worker may still be writing.

## Checks

Run `cargo test --locked on_worker` and `sh tests/linux.sh`. The
[observer](../../tests/library/consume-worker.c) checks the allocation
address at both writes and at release. The [trace](../../tests/library/mutate-worker.sh)
requires a worker write, a join, a parent write and one parent release
in order. Failed startup skips the worker and the join. The observer
also injects a join error and checks for SIGABRT before any parent
access or release. Missing permission prevents allocation.
