# 0660. Check live keys and values before replacing the store

## Can compaction drop a key with an empty value?

Suppose a transaction puts an empty value under the empty key and
deletes a second key. Both operations carry zero value bytes. What
must a reader see after compaction and the next commit?

```sh
rg -n 'reopen|compact\(|publish\(' examples/store-compact/src/bin
rg -n 'rebuild|entryAt|append\(|keyStart|valueStart' examples/store-compact/src/lib.alu
rg -n 'fn (entryAt|put|delete|compare)|Kind.Delete|live' examples/{store-index,ordered-bytes}/src
rg -n 'fn (commit|reopen)|recordSynced' examples/store/src/lib.alu
```

Follow the [index update](../../examples/ordered-bytes/src/lib.alu).
A delete removes the entry. A put keeps both byte ranges even when
both are empty. The [compactor](../../examples/store-compact/src/lib.alu)
walks the live prefix with `entryAt`. The backing sequence can still
contain retired slots after a delete. Iterating every slot could
restore a deleted key.

## Decision

Require a clean end to the [source log](0620-store-commit.md).
Refuse an incomplete or corrupt tail even when its prefix contains
valid transactions. Encode each live entry as a separate
[version 1 frame](0600-store-log.md) in unsigned lexicographic key
order. A put that fit in its original transaction fits alone in a
65,547-byte frame. Grow the output buffer as frames accumulate.
The frame limit applies to each transaction independently.

Rebuild the [ordered index](0630-store-index.md) over the complete
candidate. Compare each key and value byte for byte with the source
entry at the same position. Require both walks to end together.
Only then can the [command](../../examples/store-compact/src/bin/compact.alu)
call [publish](0650-store-publication.md). A valid checksum alone
would allow a replacement that omitted a whole transaction.

The comparison keeps both logs and their indexes in memory.
Compaction discards the old frame boundaries and offsets. Splitting
a batch costs 12 extra bytes per additional frame. Repeating compaction
produces identical bytes, even when the first pass made the log larger.
The next commit opens the new file and appends one checked transaction.
Keys outside that transaction retain their compacted values.

## Who excludes a stale writer?

```sh
rg -n 'directory_grant|release_root' src/adr_0039_native_backend/entry.rs
rg -n 'publication_grant|publish_sibling|sync_publication' src/adr_0071_host_environments/publish.c
```

The provider compares the create, rename and sync grants. The native
entry point opens the read grant separately. Only the launcher can
establish that all four name the same stable managed directory.
Exclude other writers through every name and descriptor before the
scan until acknowledgement or reconciliation. Otherwise an intervening
append can disappear even when both indexes agree.

Start with a synced regular file and directory. Require the
[publication guarantees](0650-store-publication.md#filesystem-assumptions)
for atomic rename, file sync and directory sync. A reader must keep
its offsets with the open file that supplied them. After an uncertain
rename the old and new maps can agree, so a lookup cannot identify
the visible generation. Follow the [reconciliation procedure](0650-store-publication.md#what-the-writer-knows)
before the next write.

## Evidence

Run the [package checks](../../examples/store-compact/README.md#verify-compaction)
on a native host. The [Python oracle](../../examples/store-compact/verify.py)
derives the expected frames from the original live map. It checks every
byte of the new file and decodes the output of a fresh `replay`.

On arm64 macOS, two open readers kept all 5,187 original bytes.
A fresh reader saw 5,156 bytes. Repeating compaction preserved those
bytes. The all-deleted history produced a zero-byte file.

A second history included a 65,530-byte value under the empty key.
Compaction grew that log from 65,596 to 65,605 bytes. The next
`commit` appended 38 bytes. It deleted the empty key, updated `a`
and added `x`. Replay preserved the empty value under `a\x00` and
the byte `80` under the key `ff`.

The [fault checks](../../examples/store-compact/faults/io.h) reuse the
[publication fixture](../../examples/store-publication/faults/io.h).
Killing the compactor after file sync left the original name intact.
Killing it just after rename left the replacement visible. The tests
also exercise both outcomes of an uncertain rename. The kernel and
page cache survive these tests. Power loss remains outside the check.
