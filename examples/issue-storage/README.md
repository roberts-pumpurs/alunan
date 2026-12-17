# Store issue edits in SQLite

Use the native [Alunan caller](tests/caller/src/main.alu) to create an
issue, close it and read the committed edit. Run these commands in
`examples/issue-storage` with Alunan on `PATH`. The [adapter](adapter.py)
requires `/usr/bin/python3` with the standard `sqlite3` module and
SQLite 3.37 or newer for `STRICT` tables.

```sh
package=$PWD
private=$(mktemp -d)
(cd tests/caller && alunan build --locked -o "$private/caller")
issue() (
    cd "$private" || exit 1
    env -i ALUNAN_TOOLS=1 ALUNAN_TOOL_issue_store="$package/adapter.py" \
        ALUNAN_ARGV_issue_store=all ./caller && printf '\n'
)
printf 'create 1\nFix "Save" in Rīga' | issue
printf 'edit 1 1 0\nFixed "Save" in Rīga' | issue
printf 'fetch 1\n' | issue
printf 'event 1\n' | issue
```

The shell function adds a newline after each successful reply for
display. Each call starts a new process. The launcher selects the database by
running the caller in the same private directory each time. Keep that
directory to reopen `issues.sqlite3`. The provider grants the absolute
executable and its arguments. It passes no environment entries.
Grant only a trusted copy of the adapter. The child has the launcher's
OS access. See [ADR 0710](../../docs/adr/0710-issue-storage.md) for
the trust assumptions and what to do after a lost reply.

## Use the library

Add `issue_storage = { path = "../issue-storage" }` under
`[dependencies]` in a sibling package. Import the [functions](src/lib.alu)
with `use issue_storage::{Issue, StoreError, create, fetch, edit, event};`.
Run on the launch thread with `needs Spawn, ChildWait, SignalSend, Stall`.

```alu
create(open, title, &mut dest)
fetch(id, &mut dest)
edit(id, expectedVersion, open, title, &mut dest)
event(eventId, &mut dest)
```

IDs and versions are `u64`. Pass a `Bool` for `open` and `Bytes` for
`title`. Each call returns `Result<Issue, StoreError>`. On success, read
`id`, `version`, `open` and `eventId` from the issue. Check
`issue.titleLen <= dest.len()` before taking `&dest[0..issue.titleLen]`.
Copy the title before reusing the buffer.

Use `let mut dest = [0u8; 1024];` to fit any title. A smaller buffer
can return `StoreError.Full`. Create and edit check capacity before
launch. On `StoreError.Stale`, fetch the current version before deciding
whether to resubmit the edit. Pass the successful edit's `eventId` to
`event` to read that version later. No call publishes an event.

## Caller input and output

Send one ASCII header followed by LF. For create and edit, append the
exact UTF-8 bytes of the title. A final LF becomes part of the title.

| Header | Result |
| --- | --- |
| `create OPEN` | Assign a new issue ID at version 1. |
| `fetch ID` | Read the current issue. |
| `edit ID EXPECTED_VERSION OPEN` | Replace both fields, increase the version and record one event. |
| `event EVENT_ID` | Read the snapshot that the edit committed. |

Use `1` for open and `0` for closed. IDs and versions use positive
decimal integers through `9223372036854775807`. Supply 0 to 1,024
UTF-8 bytes per title, as in the
[document exporter](../document-records/README.md#accepted-json).
The title can contain quotes, newlines and NUL.

Success writes `v1 ID VERSION OPEN EVENT_ID`, LF and the exact title
bytes. Create and fetch return zero in the event field. The edit above
returns `v1 1 2 0 1` followed by LF and `Fixed "Save" in Rīga`.
Event 1 returns that same result even after another edit.

| Exit | Meaning |
| --- | --- |
| 0 | Success |
| 2 | Invalid input or missing `ALUNAN_TOOLS=1` at entry |
| 3 | Missing issue or event |
| 4 | Stale version |
| 5 | Storage failure |
| 6 | Missing executable or argument grant |
| 7 | Tool or reply failure |

## Adapter protocol

The library passes separate arguments. The first is `v1`. The next
arguments are the header fields in order. Create and edit append one
more argument, the lowercase hexadecimal encoding of the title. Even
an empty title has an argument. Hex preserves NUL bytes across
[the process boundary](../../docs/adr/0402-granted-tools.md#arguments-and-environment).
Anyone who can inspect the arguments can recover the title.
The adapter uses the same reply format and statuses 0, 2, 3, 4 and 5.

## Verify

```sh
alunan check --locked
alunan test --locked
alunan lint --locked
alunan fmt --check
(cd tests/caller && alunan check --locked && alunan lint --locked && alunan fmt --check)
python3 -B tests/adapter.py
python3 -B verify.py "$(command -v alunan)"
```
