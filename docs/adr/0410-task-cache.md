# 0410. Invalidate the previous success before running a task

## Question

`check` succeeded yesterday. Today its input changes, the command fails
and the developer reverts the edit. Can the runner skip `check` tomorrow
if the old output files still match?

```sh
rg -n 'fn (lookup|invalidate|publishSuccess)|replaceFile' examples/task-cache/src
rg -n 'fn (taskIdentity|fileName|encodeSuccess|reusable)' examples/task-cache/src
rg -n 'invalidate|lookup|publishSuccess' examples/task-cache/tests/caller
rg -n 'publication_grant|publish_sibling|UnknownProgress' src/adr_0071_host_environments/publish.c
```

No. The [writer](../../examples/task-cache/tests/caller/src/bin/store.alu)
invalidates the file before it reads the simulated outcome. Follow
the [verifier](../../examples/task-cache/verify.py) to see how the
[reader](../../examples/task-cache/tests/caller/src/main.alu) checks the
original key after a failure. In a runner, check the order of calls
around launch. Check the [launcher configuration](../../examples/task-cache/README.md#configure-the-launcher)
to see whether reads and writes use the same directory.

## Decision

Keep one file per task name in a dedicated local cache. If each
[task key](0405-task-keys.md) had its own file, the reverted input could
select yesterday's success. Replacing the task's file with an unsuccessful
record before launch rules that out. Failure, cancellation and interruption
need no cleanup write. Only a successful command with freshly observed
outputs earns a new success record.

Use the lowercase hexadecimal SHA-256 digest of the exact task name as
the filename. This keeps the component at 64 bytes even for long names.
`check` and `Check` select distinct files even on case-insensitive volumes.
To find a task's file, hash the name without a trailing newline.

```sh
printf %s check | shasum -a 256
```

The [record](../../examples/task-cache/src/record.alu) starts with
the ASCII bytes `ATC`, version byte 1 and a state byte. State 0 ends
the record after five bytes. State 1 adds the task name digest, the task
key and the observed output digest in that order. The compiler checks
that each argument has 32 bytes. At lookup, `reusable` encodes the
expected success. The reader needs at most 102 bytes to distinguish
an exact match at EOF from a file with the same 101-byte prefix.
An extra byte, an unsupported version or another task's record causes a miss.

## Tradeoffs

A crash after invalidation can cost a rerun even if the command never
started. A lost success publication also costs a rerun. A failed
[replacement](0175-file-publication.md) can leave new bytes visible.
Propagate that error. A retry could overwrite the visible result.

A hash hides the task name in a directory listing. The record assumes
collision resistance and a trusted single writer. Anyone who can replace
cache files can forge a success. The cache cannot tell whether the caller
observed every output or whether a file changed after observation.
