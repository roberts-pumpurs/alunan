# 1202. Check effect declarations and directory grants separately

## Can the session caller omit the clock if it handles every error?

```sh
rg -n 'fn (issue|authorize)|needs |Entropy.fill|MonoNow.now' examples/issue-auth/src/lib.alu
rg -n 'fn (main|denied)|match (issue|authorize)' examples/issue-auth/tests/caller/src/main.alu
rg -n 'callee.needs|call_providers|declares its effects here' src/adr_0036_compiler_architecture/lower.rs
rg -n 'active.iter|resources::allowed|does not declare' src/adr_0007_explicit_effects.rs
```

No. Follow the [call](../../examples/issue-auth/tests/caller/src/main.alu)
to [`issue`](../../examples/issue-auth/src/lib.alu). It can ask for the
time before returning `Err(IssueError.Clock)`. The caller must supply
`MonoNow` to make the call. In [lowering](../../src/adr_0036_compiler_architecture/lower.rs),
follow `callee.needs` into `call_providers`. The [effect check](../../src/adr_0007_explicit_effects.rs)
looks for a local handler and then checks the caller's declaration.
An outer caller cannot supply a missing declaration in a helper.

## Decision

Pair the [reference rules](../reference/effects.md) with two independent
checks. For [static errors](../../tests/conformance/effects/declarations.py),
keep the real session library and reduce the caller to one call.
Remove each service first from the library and then from the caller.
Check the [diagnostic](0700-check-diagnostics.md) at the operation or
call and follow the related labels to the signatures. A wrong import
could also make checking fail. The exact ranges distinguish those errors
but tie the test to the source spelling.

For [native grants](../../tests/conformance/effects/grants.py), keep the
compiled command fixed and change its launch environment. Check the
files as well as the process result. A compiler diagnostic cannot tell
us which directory the launcher supplied.

## Why can two failures return 2 after different amounts of input?

```sh
rg -n 'ReadDir|AppendDir|Store.pattern|fn commit|reopen\(|recordSynced' examples/store/src
rg -n 'fn directory_key|fn explain|operations.insert' src/adr_0071_host_environments/mod.rs
rg -n 'directory_grant|release_root|f\{entry\}' src/adr_0039_native_backend/entry.rs
rg -n 'getenv|grant_read|grant_append|open_regular' src/adr_0071_host_environments/files.c
```

The [native entry point](../../src/adr_0039_native_backend/entry.rs)
acquires both directories before calling `main`. Without an append grant
it returns 2 with the input offset still at zero. With a managed but empty
append root, [`main`](../../examples/store/src/bin/commit.alu) reads the
20-byte frame before the file open fails. It also returns 2. Passing
a regular file as stdin lets the test inspect the shared offset after
exit without changing the command.

[`commit<S, A>`](../../examples/store/src/lib.alu) passes `readDir`
to `reopen`. Follow [`readFile`](../../examples/file-reader/src/lib.alu)
to `dir.openRead(name)`. After a clean scan, `commit` passes `appendDir`
to [`recordSynced`](../../src/library/recordSynced.alu), which calls
`dir.openAppend(name)`. The common `S` fixes the path policy.
The [launcher](0121-directory-inputs.md) must point both grants at the
[same file](0620-store-commit.md). The compiler cannot establish that
two host paths identify the same file.

## Which log does `replay` read?

```sh
rg -n 'policy::Store|ReadDir|Store.pattern' examples/store/src/bin/replay.alu
rg -n 'Archive|readers|mutant|expected_log' tests/conformance/effects/grants.py
```

The [replay mutation](../../tests/conformance/effects/grants.py) changes
one import to `Archive as Store`. Both policies specify `store.log`.
Searching for `ReadDir<Store>` finds the same parameter in either version.
Follow the import to the declared name, then read `directory_key` to
find the required grant. The changed command rejects the original grant
alone. With both grants it returns the archive's bytes. Exit status
and output length agree, so compare the entire output with the expected
frames. The [store verifier](../../examples/store/verify.py) supplies
the independent encoder.

[`explain --host`](../../src/adr_0071_host_environments/mod.rs) reports
the two keys for `commit` and just the read key for `replay`. It shows
one path per reachable host operation. To find both clock reads in
the session library, search for `MonoNow.now`. To find the actual log,
follow the environment into [`directory_grant`](../../src/adr_0071_host_environments/files.c)
and check the bytes under each root.
