# 0670. Read an indexed value from one open store generation

## Which value survives a rename between scan and read?

A reader finishes scanning `store.log`. Before it calls `readAt`, a writer
replaces the name. The new file stores the key at another offset with
a different value. Which bytes reach stdout?

```sh
rg -n 'openRead|readInto|rebuild|lookup|readAt|ReadFile.close' examples/store-query/src
rg -n 'fn (reopen|readFile)|ReadFile.close' examples/store/src/lib.alu examples/file-reader/src/lib.alu
rg -n 'read_regular_at|pread\(' src/adr_0071_host_environments/files.c
```

In the [reader](../../examples/store-query/src/main.alu), `main` opens
the file once and lends it to `query`. Follow that borrow into `locate`
for the sequential scan and back to `query` for the
[positioned read](0610-positioned-file-reads.md).
The host calls `pread` on the old file. A fresh query opens the replacement
and computes its own offsets. The [rename](0650-store-publication.md)
changes which file the name selects.

[`store::reopen`](../../examples/store/src/lib.alu) calls `readFile`,
which closes the file before returning its bytes. Opening the name again
could return unrelated bytes at a valid offset. The query keeps its own
scan loop so it can retain the file through lookup. The type
`ReadFile<Store>` identifies the path policy. A `ValueRange` carries
only an offset and a length. To check which file supplied them, follow
the borrow across both functions.

## Query complete transactions

```sh
rg -n 'fn (lookup|rebuild)|readTransaction|index.stop' examples/store-index/src/lib.alu
rg -n 'fn (frameSize|readTransaction)|Stop.Incomplete' examples/store-log/src/decode.alu
rg -n 'valueStart|valueEnd|Stop.Corrupt|writeAll' examples/store-query/src
```

The [index](0630-store-index.md) checks a whole transaction before
applying any operation. If an append stops after a delete but before
the frame ends, the previous value remains visible. A clean end and
`Stop.Incomplete` give the same hit and miss statuses. A corrupt frame
can hide later transactions. The query returns 4 without a value, even
when the key occurs in the accepted prefix. Use
[replay](../../examples/store/README.md#interpret-the-result) to inspect that prefix.

`locate` checks that `valueStart <= valueEnd <= index.end` and that the
accepted prefix fits in the snapshot. It frees the snapshot and index
entries before returning. A zero-length range is a hit. For a nonempty
range, `query` reuses the key buffer and advances by the number of bytes
each read returns. A zero count before the end is an error.

`main` closes the file once before it writes any bytes. A file close
failure returns 2 with empty stdout. Discard output on status 2 because
a write can fail partway through and the [launcher](0121-directory-inputs.md#cleanup)
can report a directory close failure after the last byte.

## Cost and writer assumptions

Each query reads the file to EOF and keeps those bytes in memory.
The ordered index needs space for the largest live key set during
replay. A single insert or delete can move every live entry. Binary
search saves key comparisons during lookup. The reader still pays for
the full rebuild and reads the selected value a second time.

Use one writer in a stable managed directory. The writer can
[append](0620-store-commit.md) or publish a complete file by atomic
rename. It must preserve existing bytes through all open descriptors
and aliases. An open file survives rename but offers no protection
against in-place edits or truncation. An append can become visible
before the writer acknowledges it. A hit establishes no durability
guarantee.

## Check the generation

```sh
rg -n 'rename|query_pread|STORE_OFFSET|replacement|reopen\(' examples/store-query/{faults/io.h,verify.py}
```

The [native checks](../../examples/store-query/README.md#verify-the-reader)
compare each query with a Python byte map and a fresh replay. The
[fault fixture](../../examples/store-query/faults/io.h) replaces the
file when the sequential read reaches EOF. The open reader must return
5,120 bytes at offset 71 for the key `6b 00`. In the replacement that
range contains only dots. A fresh query must return `new` at offset
65,561. The different values expose a stale offset even when the read
succeeds in full. This test changes the value deliberately.
[Compaction](0650-store-publication.md) must preserve it.
