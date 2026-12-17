# Reuse a successful task result

Add `task_cache = { path = "../task-cache" }` under `[dependencies]` in a
sibling package. The [reader](tests/caller/src/main.alu) and
[writer](tests/caller/src/bin/store.alu) show the required effects.
In a combined caller, import `FsClose as PublishClose` from
`std::fs::publish` to distinguish it from `FsClose<Cache>`.

## Configure the launcher

Use a private local directory for one project. Keep the directory outside
the project inputs and outputs. Give one runner exclusive access and
serialize its writes. Keep task commands out of the cache. The launcher
controls the directory, its ancestors, mounts and temporary names
throughout the run.

For a read policy named `Cache`, set all four grants to the same value.

```sh
export ALUNAN_DIR_READ_Cache=managed:/absolute/path/to/cache
export ALUNAN_DIR_CREATE="$ALUNAN_DIR_READ_Cache"
export ALUNAN_DIR_RENAME="$ALUNAN_DIR_READ_Cache"
export ALUNAN_DIR_SYNC="$ALUNAN_DIR_READ_Cache"
```

The host checks that the three publication grants agree. The launcher
must also match the independent read grant. Otherwise the runner can
invalidate one directory and keep reusing a success in another.
Use a filesystem that supports atomic same-directory rename and directory
sync. See [managed reads](../../docs/adr/0029-scoped-io.md) and
[file replacement](../../docs/adr/0175-file-publication.md).

The reader rejects symbolic links. Replacement swaps the directory entry
without writing through a symbolic link or modifying other hard links.
A hard link to a regular file can still supply bytes on read. Keep
untrusted files out of the cache.

## Decide whether to run

Use a nonempty task name with only ASCII letters, digits, underscores
and hyphens. Pass the raw 32 bytes of the [task key](../task-key/README.md)
and the raw 32 bytes of the output digest. For a local byte array, pass
a slice such as `&key[0..32]`.

1. Observe all declared outputs. Use a deterministic digest that covers
   the paths and contents in a fixed order. If a required output is
   absent, skip lookup and proceed to step 3. Never use a partial digest
   or a placeholder after an observation error.
2. Call `lookup(root, name, key, outputs)` with a borrowed `ReadDir`.
   Skip the task only on `Ok(true)`. Stop on an error.
3. Call `invalidate(name)`. Wait for success before starting the command,
   even on a forced rerun. On error, stop before launch.
4. On failure, cancellation or interruption, leave the unsuccessful
   record alone. After a successful exit, observe the outputs again.
   Call `publishSuccess(name, key, newOutputs)` only if every output
   is present and readable.

The caller supplies stable observations, runs the task and decides
whether the task succeeded. The cache reads only its own records.
[ADR 0410](../../docs/adr/0410-task-cache.md) describes the format.

## Handle errors

[`lookup`](src/storage.alu) returns `Result<Bool, LookupError>`.
A missing, stale or malformed record gives `Ok(false)`. An invalid task
name, an open error other than `Missing` or a failed read or close gives `Err`.
`FinishError.Both` preserves simultaneous read and close failures.
Even if the bytes matched, a close error prevents reuse.

Both writes return `Result<Unit, StoreError>`. An invalid task name
gives `NameError.Invalid`. Other errors retain the host's `PublishError`.
Report publication errors without retrying. `UnknownProgress` means the
rename outcome is uncertain. Inspect the destination before deciding
what to do. `Published` means the new file is visible but directory sync
failed. `PublishedClose` means both syncs succeeded and closing the
directory failed.

## Verify the package

Run these commands in `examples/task-cache` with Alunan, Python 3.10
or later and a C compiler on `PATH`.

```sh
alunan check --locked
alunan lint --locked
alunan test --locked
alunan fmt --check
(cd tests/caller && alunan check --locked && alunan lint --locked && alunan fmt --check)
python3 -B verify.py "$(command -v alunan)"
```

The [native verifier](verify.py) builds both binaries and injects read,
close and publication failures. It sends simulated task results through
stdin and kills a writer after invalidation. It runs no project commands.
