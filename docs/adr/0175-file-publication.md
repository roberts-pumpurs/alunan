# 0175. Report whether file replacement took effect

Accepted for managed local directories on macOS and Linux.

## Question

A command saves a checkpoint and gets an error. Is the old checkpoint
still visible? Can cleanup delete a name reused after a rename?

```sh
rg -n 'replaceFile|PublishError' tests/library/publish.alu
rg -n 'reserve_sibling|owned|Published|UnknownProgress' src/adr_0071_host_environments/publish.c
target/debug/alunan explain --host tests/library/publish.alu
```

The [caller's match](../../tests/library/publish.alu) distinguishes
publication from failure to sync the directory. Follow the
[provider](../../src/adr_0071_host_environments/publish.c) to see
when it can still remove a temporary name. The launcher must establish
who can mutate the directory.

## Decision

`std::fs::publish::replaceFile(name, data)` acts on one managed directory.
The [declaration](../../src/adr_0071_host_environments/publish.alu)
requires FsOpenWrite, FsCreate, FsWrite, FsSync, FsClose, FsRemove,
FsRename and Stall. Import the publication effects from the same
module. Its FsSync and FsClose apply only to internal publication
owners. They grant no operations on an AppendFile. The compiler
rejects individual provider calls and publication from workers.

Set ALUNAN_DIR_CREATE, ALUNAN_DIR_RENAME and ALUNAN_DIR_SYNC to the
same `managed:/absolute/directory` grant. A missing or mismatched
grant stops the command before entry. The launcher controls the path,
its ancestors, mounts and temporary names for the entire call. Use a
local filesystem with atomic same-directory rename and directory sync.
The launcher must exclude other writers to the reserved names,
including other instances using this grant.

The destination must be one nonempty component without a leading dot,
slash or zero byte. The provider creates a sibling with mode 0600
subject to umask. Replacement uses the new file's metadata. An existing
symlink at the destination is replaced as a directory entry. The
provider never opens its target.

Try `.alunan-tmp-0` through `.alunan-tmp-9` with exclusive creation.
Skip existing names. A bounded search needs no randomness and can
fail if all ten names exist. Finish short writes, sync the file and
close it before the rename. After a successful rename, sync the
directory and close it. Success reports completion of those system
calls. Storage hardware can impose further limits on crash recovery.

| Result | What the caller knows |
| --- | --- |
| Destination, Create, Write, Sync, Close or Rename | The operation did not publish. If it created a sibling it attempted to remove it. |
| UnknownProgress | The rename returned EIO or EINTR. Inspect the destination before deciding what to do. Cleanup leaves the temporary name alone because it could belong to another operation. |
| Published | The new contents became visible and directory sync failed. Do not retry publication as error recovery. |
| PublishedClose | Both syncs succeeded but releasing the directory failed. |

Each failure carries the primary errno and a PublishCleanup value.
The latter records any additional failures to close the file, remove
the temporary entry or close the directory. It preserves which steps
failed, without a separate errno per cleanup. Never retry a close.

## Evidence

Run `cargo test --locked publication_requires` and `sh tests/linux.sh`.
The [driver](../../tests/library/publication.py) checks contents and
remaining names after every injected failure. The [fixture](../../tests/library/publication-errors.c)
interrupts the first write, writes two bytes, then tests zero progress,
failure and success. It also replaces a name immediately after a
successful rename and reports EIO. Removing that new entry fails the
test. A refused cross-device rename must leave the old file intact.
