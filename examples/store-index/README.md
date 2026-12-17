# Rebuild an ordered store index

Add `store_index = { path = "../store-index" }` under `[dependencies]`
in a sibling package. Import `Sequence` from `alloc` and `emptyIndex`,
`rebuild`, `entryAt` and `lookup` from `store_index`. See the
[external caller](tests/caller/src/main.alu) for a complete example.
Run `alunan check` once to record the [ordered byte collection](../ordered-bytes/README.md)
and the log decoder in the caller's lock.

## Read the accepted prefix

Pass the original [log bytes](../store-log/README.md) to
`rebuild(data, &mut index, alloc)` with `let mut index = emptyIndex();`.
The call needs `Alloc<A>` and `Free<A>`. On success, bind the returned
sequence to `entries` and schedule `defer Sequence.free(move entries, alloc);`.
On `OutOfMemory`, the library frees its storage and clears the index.

`index.end` counts the bytes in complete transactions before the first
rejected frame. Check `index.stop` against `store_log::Stop`.
`End` means the input ended on a transaction boundary. `Incomplete` means
the next frame needs more bytes. `Corrupt` means the decoder rejected it.
All three results allow reads of the accepted prefix.

Keep the index, sequence and unchanged log together. A rebuild replaces the
metadata. Free the old sequence before reusing the index.

- Call `lookup(&index, entries.items(), data, key)` with a byte key.
- Call `entryAt(&index, entries.items(), at)` with consecutive positions
  starting at zero. Stop at `Err(Missing.Absent)`. Keys sort by unsigned
  byte value, with a shorter prefix first. The empty key sorts first.
- Use the four absolute byte offsets of the latest put. The key occupies
  `keyStart..keyEnd`. The value starts at `valueStart` and has size
  `valueEnd - valueStart`. Check the bounds before slicing the log.
  A zero-length value is a hit. A deleted key returns `Err(Missing.Absent)`.

Use the two query functions for reads. After a delete, `entries.items()`
can still include slots outside the live prefix. The
[index decision](../../docs/adr/0630-store-index.md) explains the storage
and caller obligations.

## Verify the index

Run in this directory with `ALUNAN` set to the absolute compiler path.

```sh
set -eu
"$ALUNAN" fmt --check
"$ALUNAN" check --locked
"$ALUNAN" test --locked
(cd tests/caller && "$ALUNAN" fmt --check && "$ALUNAN" check --locked)
(cd tests/growth && "$ALUNAN" fmt --check && "$ALUNAN" check --locked)
python3 -B verify.py "$ALUNAN"
python3 -B tests/growth/check.py "$ALUNAN"
```
