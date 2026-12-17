# 0650. Publish one checked store generation

## Which log does an open reader see?

Two readers open `store.log`. A writer replaces it, then fails to sync
the directory. Can the readers still use offsets from the old log?
What does a third reader see when it opens the same name?

```sh
rg -n 'fn publish|recover|replaceFile|Published' examples/store-publication/src
rg -n 'fn (recover|readTransaction)|Stop.End' examples/store-log/src/decode.alu
rg -n 'openRead|readAt|close' examples/store-publication/reader/hold.alu
rg -n 'OLD|NEW|readers|reopen' examples/store-publication/verify.py
rg -n 'publish_sibling|sync_publication|owned|UnknownProgress' src/adr_0071_host_environments/publish.c
```

Follow the descriptor through the [reader](../../examples/store-publication/reader/hold.alu)
and [positioned read](0610-positioned-file-reads.md). Both readers
still read the old file. The third reader opens the new one. The
[provider](../../src/adr_0071_host_environments/publish.c) changes
the directory entry with `renameat` before it calls `fsync` on the
directory. Reopening the name for each lookup could apply an old
offset to unrelated bytes. Keep offsets with the descriptor that
supplied them. Open readers can delay reclamation of the old file.

## Decision

The [publisher](../../examples/store-publication/src/lib.alu) takes
the replacement as `Bytes`. Run [recovery](0600-store-log.md) over the
whole input. Only `Stop.End` permits a single call to
`replaceFile(b"store.log", ...)`. An empty log is valid. Reject a
damaged tail even when the preceding frames form a valid log.

The caller must hold exclusive writer access before it
[reopens the source](0620-store-commit.md). Require a clean end.
Derive the replacement from that one history. Replay must yield the
same live keys and values. An empty value differs from a deleted key.
Exclude appends, truncations and competing replacements through all
names and descriptors until publication and any reconciliation finish.
The publisher takes no lock. A stale replacement can lose a commit
even when every frame passes recovery.

The publisher needs only the existing [publication grants](0175-file-publication.md).
It borrows the replacement and never opens the source. Reading the
publisher alone cannot establish equivalence. The [command](../../examples/store-publication/src/bin/publish.alu)
buffers stdin through EOF, so it needs memory for the whole replacement.
The producer must check that the replacement is complete. A transfer
that stops on a frame boundary can pass recovery.

## What the writer knows

The library returns `ReplacementError` for invalid input and preserves
the provider's `PublishError`, including the primary errno and cleanup
failures. The command groups errors by what happened to the name.

| Command exit | Observation | Consequence |
| --- | --- | --- |
| 0 | Success | The provider synced and closed the file and directory. |
| 2 | Usage, input or host error | Identify the cause before assuming the old file remains. |
| 3 | Incomplete frame | No publication attempt. |
| 4 | Corrupt frame | No publication attempt. |
| 5 | Failure before rename or definite rename refusal | The old name still refers to the old file. Cleanup can leave a sibling. |
| 6 | `UnknownProgress` | Either generation can be visible. The provider leaves the temporary name alone because it could have a new owner. |
| 7 | `Published` | The replacement is visible. Directory sync failed. |
| 8 | `PublishedClose` | Both syncs succeeded. Directory close failed. |

A missing grant stops the command before entry with status 2. Treat
an unexplained status 2 or a lost acknowledgement as uncertain.
Keep other writers out. Reopen the name and compare the complete
bytes with both generations. Resolve any storage error and establish
durability before resuming writes. A successful read proves visibility
only. Never replay a publication blindly, retry a close or unlink a
temporary name based on its spelling.

## Filesystem assumptions

Start with a durable regular file in a stable
[managed directory](0120-managed-directories.md). Require exclusive
control of the provider's reserved sibling names. The local filesystem
must support atomic rename within that directory. File sync must
persist the new bytes and length. Directory sync must persist the
replacement. Recovery before directory sync requires a separate
filesystem guarantee that the old or the new entry survives intact.
The provider uses `fsync` on macOS and Linux. It does not request
`F_FULLFSYNC` on macOS.

## Evidence

The [native checks](../../examples/store-publication/verify.py) passed on
arm64 macOS and Linux and on x86-64 Linux under QEMU. They pause
two readers after their first `readAt`. Each can hold at most 4,096 of
the old log's 5,187 bytes at that point. Both finish on the old file
after a successful rename. A fresh [replay](../../examples/store/src/bin/replay.alu)
returns the 5,144-byte replacement. The [Python decoder](../../examples/store/verify.py)
finds the same updated binary value and empty value in both logs.
The deleted key stays absent.

The [fault fixture](../../examples/store-publication/faults/io.h) pauses
the publisher after a partial write, file sync, rename or directory
sync. The driver reopens the log before and after killing the publisher.
The kernel and page cache keep running. These checks cannot establish
what survives power loss.
