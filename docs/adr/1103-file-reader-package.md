# 1103. Read a whole file through a locked package

## Why does store replay free a buffer when close fails?

```sh
rg -n 'reopen|readFile|Cleanup|Buffer.free' examples/store/src/{bin/replay,lib}.alu
rg -n 'file_reader|readFile|errdefer|readInto|close|finish' examples/file-reader/{tests/caller,src}
rg -n 'Cleanup|Work|Both' src/adr_0018_finish/finish.alu
```

[Replay](../../examples/store/src/bin/replay.alu) receives a snapshot
only when [`reopen`](../../examples/store/src/lib.alu) succeeds. If the
read reaches EOF but close fails,
[`finish`](../../src/adr_0018_finish/finish.alu) moves the complete buffer
into `FinishError.Cleanup`. The store frees it before returning
`ReopenError.Close`. Replay never gets that buffer.

## Decision

Ship [`readFile`](../../examples/file-reader/src/lib.alu) in
`file_reader` under the [ordinary package rules](0068-packages.md).
The caller supplies the directory grant and allocator. The package
chooses the 4,096-byte scratch buffer and when to grow the result.
It appends only the bytes [`readInto`](../../src/library/readInto.alu)
reports. A short read continues the loop. A zero count ends it.

After an open succeeds, `readFile` saves the load result and consumes
the file in one close attempt. Propagating the load error before that
call would lose the close error. If a read, length check or allocation
fails, `load` frees the partial buffer before close. The caller gets
`FinishError.Work` if close succeeds and `FinishError.Both` if it fails.

## Consequences

Follow the [caller's lock](../../examples/file-reader/tests/caller/alunan.lock)
to find the implementation. A search for `readFile` alone cannot tell
which package supplies it. The lock pins the path and version. Local
edits at that path still change the build. Follow the
[host bindings](../../src/adr_0071_host_environments/bindings.rs)
for the grant checks and the [native close](../../src/adr_0071_host_environments/files.c)
for the distinction between `CloseUncertain` and `Failed`.

The [verifier](../../examples/file-reader/verify.py) relocates the caller
and package together. Its [native probe](../../examples/file-reader/tests/caller/faults.c)
limits reads to 1,024 bytes. On an 8,193-byte file, the caller checks
every byte even when close reports an interruption. The trace shows
one live allocation at close and a release afterward. Refusing the
second read or a growth request reverses that order. The same cases
passed with the original `std::fs::readFile` import.

In a copy of the store, importing `file_reader::readFile` in place of
`std::fs::readFile` changed only source locations in
`alunan explain --host --locked --bin replay`. Both binaries returned
the same 65,924 bytes for the five transactions in the
[store test](../../examples/store/verify.py). Appending an incomplete
or corrupt tail preserved that output and changed the exit status to
3 or 4 respectively. Without the directory grant both exited 2 with
empty output.
