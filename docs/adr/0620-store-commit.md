# 0620. Check the log before appending one transaction

## Can the writer append after an interrupted delete?

In the [test history](../../examples/store/verify.py), the first frame
ends at byte 290. The second frame deletes a key and replaces its value.
Kill the writer after 14 more bytes, just after the delete. Can the next
invocation append a new transaction?

```sh
rg -n 'fn (commit|reopen)|readTransaction|recover|recordSynced' examples/store/src
rg -n 'appendSome|persist|sync\(|close\(' src/library/{append,recordSynced}.alu
rg -n 'O_APPEND|fsync|close_regular' src/adr_0071_host_environments/files.c
rg -n 'release_root|failed' src/adr_0039_native_backend/entry.rs
rg -n 'HISTORY|kill-partial|refuse' examples/store/{verify.py,faults/io.h}
```

Follow the [store](../../examples/store/src/lib.alu) through
[recovery](../../examples/store-log/src/decode.alu). Only `Stop.End`
allows an append. At 304 bytes, recovery reports `Incomplete` at 290.
The old value survives. Appending behind the partial frame could put
an acknowledged transaction beyond the point where replay stops.
The source shows the name and the two grants.
The launcher determines whether both opens reach the same file.

## Decision

Accept exactly one [version 1 frame](0600-store-log.md). Check every
operation and reject trailing bytes. A caller can use `store_log::append`
or pass the same bytes on stdin. The store validates even the encoder's
output because the two sources share the same interface.

Read the existing file to EOF and close it. Scan from byte zero on
every commit. A read or close failure leaves the writer without a
verified end, so it refuses the append. An incomplete or corrupt tail
also stops the writer. Replay still returns the complete prefix up to
`Recovery.end` and the reason it stopped. Neither command truncates the
tail or searches for a later frame.

The scan takes time and memory proportional to the file size. Remembering
a previous end would save work but would miss bytes left by a failed
write. A full scan also keeps the decision about whether to append in
one place. A caller that needs the operations can walk the accepted
bytes with `readTransaction` and `nextOperation`.

## What the writer knows

[recordSynced](../../src/library/recordSynced.alu) opens the file for
append. A short write advances by the confirmed byte count. The next
write offers only the remaining bytes. After the last byte, the writer
requests file sync. It attempts close once even if append or sync fails.

| Observation | Consequence |
| --- | --- |
| The library refuses before append. | This call wrote no bytes. |
| Append, sync or file close fails. | The outcome is uncertain. The file can contain none, part or all of the new frame. |
| File sync and close both succeed. | The library acknowledges the transaction. |
| The process dies before reporting success. | A complete transaction can survive without an acknowledgement. |

A caller must reconcile an uncertain result with the previous history
before issuing another transaction. Keep the writer exclusive during
reconciliation. A complete frame counts on replay even if sync failed.
Reading it back does not establish durability. After an I/O failure,
resolve the storage error and establish a durable log before resuming.
Repeating a request can duplicate it. The log carries no request IDs.

The native [entry point](0121-directory-inputs.md#cleanup) can replace
any application result with status 2 if closing a directory fails.
A missing grant also returns 2, before entry. Treat status 2 alone as
insufficient evidence that the file stayed unchanged.

## Filesystem assumptions

Use a [managed local directory](0120-managed-directories.md) on Darwin
or Linux. The launcher must create a regular file, sync it and sync its
parent directory before use. Keep the path, mounts and file identity
stable across both opens. Exclude replacement, truncation and writes
through any other name or descriptor. Hold exclusive access from before
the scan through the acknowledgement. The library takes no lock.

Both hosts use `O_APPEND` and `fsync`. For recovery after a crash, the
filesystem and device must preserve the synced prefix and its length.
An interrupted append must leave that prefix followed by zero or more
initial bytes of the new frame. A successful file sync must persist
the new data and file length. No directory entry changes during commit,
so the command needs no [publication grants](0175-file-publication.md).
On macOS the provider issues no `F_FULLFSYNC`. A device that loses
writes after reporting a successful sync falls outside this guarantee.

## Evidence

The [native checks](../../examples/store/verify.py) compare reopened
bytes and key values with an independent Python history. On arm64
macOS and Linux, all 34 cuts inside the second frame and ten damaged
tails prevented a later append. The same checks passed for Linux x86-64
under QEMU. The [fault tests](../../examples/store/faults/io.h)
interrupt the writer after the delete, before sync and after close.
The last two cases replay the full transaction without an acknowledgement.
Killing a process leaves the kernel and its page cache running. These
tests cannot establish what survives power loss.
