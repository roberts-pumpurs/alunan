# 0189. Walk two directory levels under explicit grants

Accepted for macOS and Linux.

## Question

If a listed directory becomes a symlink before open, can the visitor
see the target's children? What if a file disappears before inspection?

```sh
rg -n 'walkDir|EntryKind|visit\(' src/library/walkDir.alu
rg -n 'walk_grant|descend|fstatat|end_walk' src/adr_0071_host_environments/walk.c
target/debug/alunan explain --host tests/library/walk.alu
```

Follow `FsInspect.walk` to the [provider](../../src/adr_0071_host_environments/walk.c).
The launch check compares the three roots. Each child lookup uses
one component from the open parent directory. Read the
[visitor](../../src/library/walkDir.alu) for the name and kind passed
to Alunan code.

## Decision

Use `std::fs::walk::walkDir` for the entries of a directory and the
entries of its immediate subdirectories. Keep [visitDir](0174-directory-listing.md)
for callers that need only names in the root. Walking requires Stall,
the callback effects and three grants for the same managed absolute path.

| Effect | Launch key | Use |
| --- | --- | --- |
| FsList | ALUNAN_DIR_LIST | Enumerate entries |
| FsInspect | ALUNAN_DIR_INSPECT | Inspect the final component without following links |
| FsOpenRead | ALUNAN_DIR_DESCEND | Open one child directory for enumeration |

Each value takes the form `managed:/absolute/path`. The launcher controls
the root, ancestors and mounts for the duration of the grant. Reject a
symlink at the root. Never pass a composed child path to the OS.
Use fstatat with AT_SYMLINK_NOFOLLOW. Only a directory in the first
level can trigger openat. Require O_DIRECTORY and O_NOFOLLOW again
at open. A symlink substituted between the two calls causes an open
failure. Another real directory may replace the original. The result
is a sequence of observations, not a snapshot. No grant reads file
contents.

Report ENOENT on inspection or child open as `EntryKind.Vanished` with
the enumerated relative name. Report a symlink as Link, including a
dangling link. Keep a second-level directory in the result and stop
there. Skip dot and dot-dot. Use the host order and emit each directory
before its children.

`walkEntries` returns the number of bytes used in caller storage. Each
record contains a one-byte tag, the relative path and a zero terminator.
Tags 1 through 5 mean Directory, File, Link, Vanished and Other.
A slash separates two components. Preserve the bytes of each name.

`walkDir` calls the visitor with the path and kind after every cursor
has closed. A false reply stops further visits. The caller must supply
space for the entire walk even on early stop. On failure ignore the
buffer. No visitor runs. Use [ListError](0174-directory-listing.md)
for open, enumeration or inspection, full storage and release errors.
Consume both cursors even after a child failure. Retain the first
failure if a second close also fails.

## Check

Run `cargo test --locked directory_walk` and `sh tests/linux.sh`.
Remove each effect and launch grant. Mismatch each root. The
[fault tests](../../tests/library/walk-errors.c) delete a file before
inspection and a directory before open, substitute a link, and fail
child setup, inspection and release. Require child then parent release.
Fit exactly 128 bytes, then exceed the limit by one. Check links, a
FIFO, an embedded newline and a non-UTF-8 name on Linux.
