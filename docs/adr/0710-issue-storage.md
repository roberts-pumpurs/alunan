# 0710. Commit each issue edit and its event together

## Question

Two processes read issue 1 at version 1. Both try to close it. Which
title can a notifier read if one edit fails during event insertion?

```sh
rg -n 'edit\(|event\(|runTool|issue_store' examples/issue-storage/{src,tests/caller/src}
rg -n 'BEGIN|UPDATE issues|INSERT INTO events|as db, db|issues.sqlite3' examples/issue-storage/adapter.py
rg -n 'prepare_tool|ALUNAN_TOOL_|ALUNAN_ARGV_|launch_child' src/adr_0071_host_environments/child.c
```

Follow the [caller](../../examples/issue-storage/tests/caller/src/main.alu)
through the [library](../../examples/issue-storage/src/lib.alu) to the
[adapter](../../examples/issue-storage/adapter.py). The version check
and the update run in the same SQLite transaction as the event insert.
If the insert fails, the first writer loses its update. The other writer
can still match version 1. Once one commits version 2, the other cannot
match version 1 again. The event stores the winning title and open flag.
A later edit cannot change the result of that event lookup.

## Decision

Create assigns an issue ID and starts version 1. Only edits produce
events. Each edit supplies the expected version and replaces both the
title and open flag. Even an edit that repeats both fields advances the
version. SQLite assigns event IDs across all issues. The adapter binds
values to fixed statements.

`BEGIN IMMEDIATE` reserves the writer before the version check.
`UPDATE ... RETURNING` supplies the exact fields for the insert.
`UNIQUE (issue_id, version)` prevents a second event for that version.
In `main`, the connection context commits on normal exit and rolls back
on an exception, including `SystemExit`. The adapter writes stdout
after it leaves that context.

The first create sets SQLite's `user_version` to 1. The adapter refuses
an unknown version or an unversioned database that already has a schema.

Use one native [granted tool](0402-granted-tools.md) per request.
The compiler has no SQLite operation or reviewed SQLite import. Grant
the dedicated adapter by absolute path. Granting the Python interpreter
itself with arbitrary arguments would let a caller supply code.
The [launcher](../../examples/issue-storage/README.md) chooses a private
working directory. The request names neither a database nor a statement.

## Tradeoffs

A search for `edit` in Alunan shows the process effects. To find the
database file, follow `issue_store` to the launcher's grants and
working directory. To check rollback, read the Python transaction and
the SQL. Neither the Alunan checker nor a file grant confines this child.
It runs with the launcher's OS credentials. Keep the executable, Python
installation, directory, database and SQLite side files under trusted
control. The adapter checks for a database symlink before opening the
file. That check cannot stop another writer from replacing the path
between the check and the open.

Each call starts a process and opens a connection. Anyone who can
inspect its arguments can recover the title.
The transaction relies on Python's sqlite3 driver, SQLite locking and
journal recovery, and a local filesystem that honors SQLite's locks
and sync requests.

A process killed before commit leaves neither change. An interruption
after commit can lose the reply while both changes survive. Read back
the issue before retrying. Repeating an edit with the old version cannot
create another event. Retrying a create can create another issue.
Event lookup does not deliver notifications or track subscribers.

## Evidence

Run the [package checks](../../examples/issue-storage/README.md#verify).
The [native comparison](../../examples/issue-storage/verify.py)
starts a new caller per request. It checks grants, UTF-8 bytes and old
event snapshots after another edit. The [adapter tests](../../examples/issue-storage/tests/adapter.py)
start two writers at the same version. A trigger aborts an event insert.
A separate test kills the adapter at the start of `COMMIT` after both
writes. These runs exercise process restart on one local filesystem.
They do not simulate power loss.
