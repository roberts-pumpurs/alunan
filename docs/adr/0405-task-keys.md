# 0405. Identify a task by its declared fields and observed inputs

## Question

If you remove `--locked` from `check`, why does the key for `test`
change while the keys for `format` and `lint` stay the same?

```sh
rg -n 'tasks\.|deps|locked' examples/task-config/tasks.toml
rg -n 'fn (findTask|addArray|startKey|addDependency|addFile)|Entries.Deps' examples/task-key
rg -n 'TopologicalSorter|dependencies|changed\(' examples/task-key/verify.py
```

The [manifest](../../examples/task-config/tasks.toml) lists `test`
first. Follow [keys](../../examples/task-key/verify.py) to see why
the verifier computes `check` first. The [caller](../../examples/task-key/tests/caller/src/main.alu)
selects one declaration by name. For each dependency it pairs the
name in the manifest with the next 32 bytes from stdin. The reader
has to follow both loops to check that the names and keys agree.

## Decision

Hash the decoded fields of one task in a fixed order. Hashing the
manifest would also invalidate unrelated tasks after a comment edit.
Include the executable grant name and a digest of the observed tool
bytes. Replacing a tool under the same name changes every task that
uses it. Include output paths as configuration. The runner must check
the outputs separately before reusing a result.

The [encoder](../../examples/task-key/src/key.alu) starts with the ASCII
bytes `alunan.task-key` and version byte 1. Each field has a one-byte
ASCII tag, an unsigned 64-bit big-endian byte count and that many bytes.
This distinguishes two arguments `a`, `bc` from `ab`, `c` and preserves
empty values. The [caller contract](../../examples/task-key/README.md)
defines the order. The [Python comparison](../../examples/task-key/verify.py)
spells out the tags independently.

Hash each file with [incremental SHA-256](../../examples/task-key/src/sha256.alu).
Include its path and its 32-byte digest once. The result is independent
of read boundaries. Record a missing path separately. A failed read
does not establish absence.

## Tradeoffs

The library needs no list of files or buffer as large as the input.
The caller owns the partial block for each active hash. It must keep
the block with the right state and stop after finalization. It must
also supply stable observations in deterministic order. The library
cannot tell whether a file changed between a read and a launch, or
whether a dependency key came from the named task.

To trace a key change, follow the caller's field order and the
dependency keys. The final digest alone cannot identify the field
that changed. A key grants no access to a file or executable. It
does not record task success or publish a cache entry.
