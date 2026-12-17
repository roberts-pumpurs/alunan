# Commit and replay a managed log

Use one writer and a local [managed directory](../../docs/adr/0120-managed-directories.md).
Create the file first. Sync the file and its parent directory. Keep both
grants pointed at the same file and exclude other writers, renames and
truncation for the entire operation. The launcher must enforce these
conditions. See [ADR 0620](../../docs/adr/0620-store-commit.md) for
the filesystem assumptions and recovery procedure.

## Run one transaction

Run these commands in `examples/store` with `ALUNAN` set to the absolute
compiler path. The [caller](caller/src/main.alu) encodes a delete of
`old` and a put of the bytes `00 ff` under `new`. It commits the frame
to a fresh journal and reopens it. The two commands then use that
journal as a single transaction for a separate log.

```sh
set -eu
mkdir -p target
"$ALUNAN" build --locked --bin commit -o target/commit
"$ALUNAN" build --locked --bin replay -o target/replay
(cd caller && "$ALUNAN" build --locked -o ../target/journal)
dir=$(mktemp -d "$PWD/target/demo.XXXXXX")
python3 - "$dir" <<'PY'
import os
import sys
from pathlib import Path

root = Path(sys.argv[1])
for name in ("journal", "store.log"):
    with (root / name).open("xb") as file:
        os.fsync(file.fileno())
fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
try:
    os.fsync(fd)
finally:
    os.close(fd)
PY
ALUNAN_DIR_READ_Journal="managed:$dir" ALUNAN_DIR_APPEND_Journal="managed:$dir" target/journal
ALUNAN_DIR_READ_Store="managed:$dir" ALUNAN_DIR_APPEND_Store="managed:$dir" target/commit < "$dir/journal"
ALUNAN_DIR_READ_Store="managed:$dir" target/replay > "$dir/prefix"
cmp "$dir/journal" "$dir/prefix"
```

On success, `cmp` exits silently. Use a fresh directory for each run.

## Interpret the result

`commit` reads one [log frame](../../docs/adr/0600-store-log.md) from
stdin through EOF. The largest frame is 65,547 bytes. `replay` writes
only the accepted frames to stdout. Count the output bytes to get the
offset of the first rejected frame or the clean end.

| Exit | `commit` | `replay` |
| --- | --- | --- |
| 0 | Appended, synced and closed | Clean end |
| 2 | Input, file or host error | Discard output |
| 3 | Refused to append behind an incomplete frame | Incomplete tail |
| 4 | Refused to append behind a corrupt frame | Corrupt tail |
| 5 | Append, sync or file close failed | Unused |

After status 5 or a lost acknowledgement, reopen and compare the log
with the prior history. Do the same for status 2 if the cause is unknown.
The launcher can report 2 after a directory close failure. Never retry
blindly. A full transaction can already be present. Neither command
repairs the log.

## Use the library

Add `store` and `store_log` as path dependencies as in the
[caller manifest](caller/alunan.toml). Use `store_log::append` with an
offset of zero. Pass just the resulting frame to
`commit(readDir, appendDir, name, frame, alloc)`. The library returns
`Ok(())` after sync and close. Of the [commit errors](src/lib.alu),
only `CommitError.Uncertain` means the call could have written bytes.

`reopen(readDir, name, alloc)` returns a `Snapshot` on a successful
read and close, even with a damaged tail. Its `data` buffer owns the
entire file. Check `recovery.stop` and use the
[codec cursors](../store-log/README.md#read-a-log) only on the first
`recovery.end` bytes. Free the buffer after the last read.

## Verify recovery

```sh
"$ALUNAN" fmt --check
"$ALUNAN" check --locked
"$ALUNAN" test --locked
(cd caller && "$ALUNAN" fmt --check && "$ALUNAN" check --locked)
python3 -B verify.py "$ALUNAN"
```
