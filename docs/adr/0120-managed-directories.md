# 0120. Require a host guarantee for directory grants

Status: Accepted for the prototype

## Question

Can a command create a missing log? Who closes the descriptor if the
host returns a file without append mode?

```sh
rg -n 'OpenError|recordSynced' tests/library/file-errors.alu
rg -n 'directory_grant|open_regular|O_APPEND|F_GETFL|close_regular' src/adr_0071_host_environments/files.c
rg -n 'LOSE_APPEND|replacement' tests/library/file-errors.c
```

Read [open_regular](../../src/adr_0071_host_environments/files.c)
to see the flags. Neither target requests creation. A rejected
descriptor belongs to the provider. A successful open hands the
close obligation to the [Alunan helper](../../src/library/recordSynced.alu).
The source records which policy the caller needs. Only the launcher
can tell you which tree it granted and how it controls that tree.

## Decision

Amend [directory launch](0085-directory-launch.md). A pathname alone
cannot tell the compiler whether the host permits devices or nested
mounts. Require the launcher to grant a managed tree explicitly.
For `&AppendDir<Logs>`, use the [policy key](0121-directory-inputs.md).

```sh
ALUNAN_DIR_APPEND_Logs=managed:/srv/app-logs ./writer
```

The launcher promises to exclude special files and mount changes
throughout the grant. It must exclude nested mounts on Darwin. An
append grant also requires reliable append placement and exclusive
control of the open file's status flags. The launcher must withhold
the grant if it cannot establish these properties. The prefix records
the host's promise. The compiler cannot verify the deployment.
A missing value, a bare path or an empty managed path fails before
entry with status 2. `alunan explain --host` shows the parameter
and policy.

Resolve the whole relative path in one lookup. Keep the existing
[policy checks](0029-scoped-io.md) and reject nonregular files and
wrong access or append flags on the returned descriptor.

* [Darwin](../host/darwin.md) uses `O_RESOLVE_BENEATH` and
  `O_NOFOLLOW_ANY`. The prototype requires macOS 27 or later and
  both SDK definitions. The first tested deployment ran 27.0.1 with
  SDK 27.2. This floor records our test coverage. It makes no claim
  about when Apple introduced the flags.
* [Linux](../host/linux.md) uses `openat2` with `RESOLVE_BENEATH`,
  `RESOLVE_NO_SYMLINKS` and `RESOLVE_NO_XDEV`. If the host returns
  `ENOSYS`, return `OpenError.Unsupported`. Never repeat a lookup
  with weaker flags.

The [file errors](../../src/adr_0071_host_environments/files.alu)
distinguish a missing name, a policy denial and a rejected descriptor.
If disposing of a rejected descriptor also fails, report
`InvalidGrantCloseFailed` or `InvalidGrantCloseUncertain`.
After a successful open, close consumes the owner even on interruption.
Report `CloseError.CloseUncertain` on `EINTR`. A second close could
affect an unrelated file. Legacy standalone tables with a boolean
callback keep their original failure variant.

## Delayed write errors

What does `recordSynced` return if the append succeeds, the disk fills
and close reports an interruption?

```sh
rg -n 'append\(|sync\(|close\(|finish\(' src/library/recordSynced.alu
rg -n 'sync_regular|SyncError_' src/adr_0071_host_environments/files.c
rg -n 'FinishError.Both|NoSpace|CloseUncertain' tests/library/file-errors.alu
```

Follow `persist` into [finish](0018-finish.md). A failed append skips
sync. After a successful append, `persist` requests sync once.
The caller still owns the file and must close it. In this example
`FinishError.Both` carries `SyncError.NoSpace` and
`CloseError.CloseUncertain`. Repeating the append could duplicate
the record.

The [provider](../../src/adr_0071_host_environments/files.c) maps
sync errors to `NoSpace`, `Quota`, `Denied`, `Interrupted`, `Unsupported`,
`BindingError` or `Io`. An interrupted sync leaves the outcome unknown.
The portable cause omits the native error number. For example, callers
cannot distinguish `EPERM` from `EACCES`. A missing callback or a
boolean callback that reports failure still gives `Failed`.

## Evidence

Run `cargo test --locked --test packages`. The [lookup test](../../tests/packages.rs)
checks the path, file kind and both symlink positions. The
[fault provider](../../tests/library/file-errors.c) reuses the number
before reporting interruption. It checks that the new descriptor
survives. The [writer](../../tests/library/file-errors.alu) matches
both the work failure and the cleanup failure. The [reader](../../tests/packages/readall/src/main.alu)
checks the full buffer length after a failed close. It also handles a
refused second allocation. The provider counts live allocations on
both paths.

[Sync tests](../../tests/library/file-errors.sh) check the bytes after
each failure and exercise both close outcomes. Run `sh tests/linux.sh`
for arm64 and amd64. On hosts without `openat2`, the test first checks
that lookup reports `Unsupported` and leaves the log empty. The fault
provider then takes a file descriptor from the test script. Production
commands have no such fallback.
