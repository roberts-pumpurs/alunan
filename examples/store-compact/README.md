# Compact a managed store

Run `compact` to replace `store.log` with one put per live key in byte
order. The command discards transaction history. If every key was
deleted, it publishes an empty file. A log with many small puts in
one transaction can grow because each put gets its own frame.

## Run the command

In `examples/store-compact`, set `ALUNAN` to the absolute compiler path.

```sh
mkdir -p target
"$ALUNAN" build --locked --bin compact -o target/compact
```

Set `dir` to the absolute path of a stable [managed directory](../../docs/adr/0120-managed-directories.md)
with a durable, regular `store.log`. Reserve the provider's
`.alunan-tmp-*` names. Take exclusive writer access before running
the command. Keep it through acknowledgement or reconciliation.
The command takes no lock. Readers can keep their open files.

```sh
ALUNAN_DIR_READ_Store="managed:${dir:?}" \
ALUNAN_DIR_CREATE="managed:$dir" \
ALUNAN_DIR_RENAME="managed:$dir" \
ALUNAN_DIR_SYNC="managed:$dir" \
target/compact
```

Exit 0 acknowledges the replacement. Use a fresh open for the
[next commit](../store/README.md#run-one-transaction). Exits 3 and 4
reject an incomplete or corrupt log. Exit 5 means publication failed
before the name changed. Exit 2 covers usage, read, compaction and
host errors. A failed directory close can override an earlier result.

Never retry automatically. On exit 6 either file may be visible.
On exits 7 and 8 the new file is visible, but directory sync or
close failed. An unexplained exit 2 or lost acknowledgement also
requires [reconciliation](../../docs/adr/0650-store-publication.md#what-the-writer-knows).
Reopen the name, check the complete bytes and establish durability
before resuming writes.

## Compact bytes in memory

Pass the entire source to [`store_compact::compact`](src/lib.alu).
On success, free the returned `Buffer` after its last use.
`CompactError.Incomplete` and `CompactError.Corrupt` describe the source.
`CompactError.Failed` covers allocation, encoding and comparison failures.
The [caller](tests/caller/src/main.alu) checks the result with a fixed
arena and a growing allocator.

## Verify compaction

```sh
"$ALUNAN" fmt --check
"$ALUNAN" check --locked
"$ALUNAN" test --locked
(cd tests/caller && "$ALUNAN" fmt --check && "$ALUNAN" check --locked && "$ALUNAN" run --locked)
python3 -B verify.py "$ALUNAN"
```

See [ADR 0660](../../docs/adr/0660-store-compaction.md) for the
equivalence check and filesystem assumptions.
