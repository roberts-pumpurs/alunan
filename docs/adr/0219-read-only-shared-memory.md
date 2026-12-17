# 0219. Read a byte from a granted shared segment

Accepted for arm64 macOS and for arm64 and x86_64 Linux.

## Question

Can the [reader](../../tests/library/shared.alu) see the byte before
its grant, or keep a reference after shutdown?

```sh
rg -n 'readShared|SharedRead' tests/library/shared.alu
rg -n 'attach_shared|SharedRead_byte|detach_shared' src/adr_0071_host_environments
target/debug/alunan explain --host tests/library/shared.alu
```

Follow [readShared](../../src/adr_0071_host_environments/shared.alu)
to the [byte load](../../src/adr_0071_host_environments/shared.c).
The result contains a copy. The call site shows a relative offset.
To find its position in the segment, read the launcher's
[`ALUNAN_SHARED_READ` grant](../host/native.md#read-only-shared-memory).
The [launch code](../../src/adr_0071_host_environments/launch.c)
owns the attachment across calls. This saves an attach and detach per
read, but a search for the call alone misses both lifetime boundaries.

## Decision

Bind one existing System V segment. The launcher must keep its identity
valid through attachment. Require `SharedAttach` for the whole segment,
`SharedInspect` for its size, `SharedRead` for a nonempty byte range and
`SharedDetach` for cleanup. Only the trusted wrapper can invoke these
operations. A reachable read selects the binding. Imports alone grant
nothing.

The kernel chooses the address for `shmat` with `SHM_RDONLY`. System V
attaches the entire segment, so the provider enforces the narrower read
range. It checks `shmctl(IPC_STAT)` while attached and compares the length
with the remaining size after the start offset. It checks each index
before adding the start. Only a copied `u8` crosses into Alunan.

The segment has a fixed size. Another process can mark it for removal,
but the attachment keeps the storage live. A regular file can shrink
after a size check and fault on the next load. We exclude files, devices,
writable attachments, protection changes and partial unmaps. The program
cannot create, look up or remove segments.

Each load uses relaxed atomic ordering. Writers must use compatible
atomic access for concurrent updates. Separate calls can observe different
versions. Reading a flag cannot establish that other bytes are ready.
The binding offers no slice, multi-byte snapshot or wait protocol.

## Shutdown

The provider installs the native stop handler before attachment.
After `SIGINT` or `SIGTERM`, a read that sees the stop flag returns
`SharedError.Cancelled`. A read already past the check can complete.
The handler never detaches memory. The command can finish its work
and join workers before `finish_host` calls `shmdt` once.

Failed inspection, invalid bounds and failed listener setup also release
a successful attachment once. Launch or cleanup failure yields status 2.
The provider never retries a failed detach. The kernel reclaims remaining
attachments at process exit. Abort and nonreturning commands have no
normal cleanup path.

## Checks

Run `cargo test --locked shared_memory` and `sh tests/linux.sh`.
The [launcher](../../tests/library/shared.py) keeps a writable attachment
and grants bytes 2 through 4 of an eight-byte segment.
The [fault fixture](../../tests/library/shared-errors.c) checks that the
kernel rejects a write into the read-only mapping. It records attachments
and detachments, raises `SIGTERM`, and marks the segment for removal before
the first read in separate runs.
