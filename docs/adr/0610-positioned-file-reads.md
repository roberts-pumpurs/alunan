# 0610. Read a stored value without moving the file cursor

Accepted for managed regular files on macOS and Linux.

## Question

A reader consumes the first byte of `K1=value`, then looks up the value
at byte offset 3. Does the next sequential read return `1` or EOF?

```sh
rg -n 'lookup|openRead|readAt|readInto|close\(' tests/library/read-at.alu
rg -n 'readAt|FsRead' src/library/readAt.alu src/adr_0036_compiler_architecture/lower/append.rs
rg -n 'FileRead|read_at' src/adr_0036_compiler_architecture/interpret.rs
rg -n 'read_regular_at|pread\(' src/adr_0071_host_environments/{bindings.rs,files.c}
target/debug/alunan explain --host tests/library/read-at.alu
```

Follow `file` in the [store reader](../../tests/library/read-at.alu)
back to `root.openRead(b"first.log")`. The two `readInto` calls consume
`K` and `1`. The [provider](../../src/adr_0071_host_environments/files.c)
uses `pread` for the intervening lookup. Seeking to the value and back
would change the offset visible to anyone sharing the descriptor.
A failed restore would leave the next read at the wrong byte.

## Decision

Import [readAt](../../src/library/readAt.alu) from `std::fs`.

```alunan
pub fn readAt<S>(file: &mut ReadFile<S>, offset: usize, dest: &mut [u8])
    -> Result<{ n: usize | n <= dest.len() }, ReadError | Overflow> needs FsRead<S>
```

The offset counts bytes from the start of the file. The result bounds
the prefix the caller can use. A short read succeeds. A valid empty
destination or a read at EOF returns zero. An offset above the largest
signed 64-bit file offset returns `Overflow` before conversion, even
for an empty destination. An I/O failure returns `ReadError`.
The caller still owns the file and must close it on every exit.
Repeated reads at a fixed offset can return the same bytes forever.
The [termination checker](../../src/adr_0045_termination.rs) therefore
excludes positional reads when checking for stream progress.

The [host catalog](../host/native-operations.md#files-and-descriptors)
groups positional calls under `FsReadAt`. An open managed `ReadFile<S>`
already permits reading every byte under `FsRead<S>`. A second grant
would authorize the same bytes. This choice means a search for
`FsRead<S>` alone cannot tell you which calls advance the cursor.
Follow `readAt` and `readInto`, or inspect the `FsRead.readAt` and
`FsRead.read` bindings in the host report. The native import check
admits `pread` only for a reachable positional read.

[Directory traversal](0320-recursive-directory-walk.md) still gives
the caller only a name. The [managed open](0029-scoped-io.md#native-directory-grants)
checks the path and the file type. A lookup takes no path and cannot
reopen a file. Concurrent changes to its contents can affect later reads.

## Checks

Run `cargo test --locked --bin alunan --test packages read_at` and
`python3 tests/native-imports.py`. The [interpreter test](../../src/adr_0029_scoped_io/owned.rs)
and the native package run the same reader on two files. The read at
`2^32 + 3` must return zero. Truncating the offset to 32 bits would
return `value`. The [fault fixture](../../tests/library/read-at.c)
interrupts the first attempt, then reports cancellation or an impossible
count. Both cases must close the affected descriptor once.
Run `sh tests/linux.sh` for both Linux targets. An emulator without
`openat2` must report `OpenError.Unsupported` at the managed open.
