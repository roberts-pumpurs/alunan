# 0085. Bind directory arguments before command entry

Status: Accepted for the prototype

Scope: [Platform requirements](README.md#platform-requirements)

## Question

Can a program append a record to a sibling of the granted log file?
What happens when appending succeeds and synchronization fails?

```sh
rg -n 'PathPolicy|recordSynced' tests/library/basic.alu
rg -n 'openAppend|persist|sync|close|finish' src/library/recordSynced.alu
rg -n 'ALUNAN_DIR_|open_regular|grant_append' src/adr_0039_native_backend src/adr_0071_host_environments
```

Follow the parameter to its nominal policy and the open to the path
matcher. Only the launcher knows the location of the actual directory.
The application cannot construct a directory from a string.

## Decision

A packaged command taking `logs: &AppendDir<Logs>` receives a directory
opened from `ALUNAN_DIR_logs=managed:/path/to/logs` under the
[managed tree contract](0120-managed-directories.md). Use the source parameter name, including
case. The same convention applies to ReadDir. A rename changes the
launch contract. A missing or invalid grant returns status 2 before
entry. Close earlier grants on setup failure and release each grant
on ordinary return. The original standalone embedding interface keeps
its caller-supplied table for append-only programs.

The launcher chooses the root. Resolve the checked relative name beneath
its descriptor. Accept one file or one child directory and a file.
Reject a symlink at either step. Linux uses openat2 with BENEATH,
NO_SYMLINKS and NO_XDEV and fails the open if the kernel lacks that
operation. Darwin requests O_RESOLVE_BENEATH and O_NOFOLLOW_ANY
in one openat call. The launcher must exclude nested mounts.
Validate the file kind on the opened descriptor. Append opens an
existing regular file with O_APPEND. No permission creates a path.

A successful open creates one owner. Borrow it exclusively to read,
append a prefix or synchronize. Request FsSync separately. A short
append commits its prefix. Never repeat that prefix after an error.
Close consumes the owner on success and failure. The [synced helper](../../src/library/recordSynced.alu)
runs sync only after all appends succeed. It combines work and close
with [finish](0018-finish.md). A failed sync cannot roll back bytes
already accepted. Successful sync gives no directory durability or
record atomicity guarantee.

Run `cargo test --locked short_appends` for forced short writes,
impossible counts and independent failures. Run
`cargo test --locked --test packages` for the real directory provider,
dynamic reads and literal, symlink and mode rejection.
