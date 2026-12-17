# 0029. Scope file operations to a directory and a path pattern

Status: Accepted

## Context

Can a grep output handler truncate `api/today.log` or write to
`api/config.toml`? Search for `struct Logs` to find the accepted names,
then `effects LogWriter` for the allowed operations. Follow the argument
to `record` to find who supplied the directory. A reviewer still needs
the host configuration to identify its location on this machine.

The [stdin pilot](../../examples/grep.alu) opens no paths itself.
The following examples add a separate log writer.

## Decision

Give the path rule a name and use it as an
[effect parameter](0006-traits-and-effects.md). Distinguish reading,
appending, overwriting, creating, deleting and renaming. Require a
capability for the requested operation. Declare each host operation
in the effects that reach the caller, including through handlers.
Give repeated effect sets a separate alias. The [library policy
decision](0035-library-policies.md) explains the provisional trait
syntax and why each policy has its own type.

```text
struct Logs implements PathPolicy {
    const pattern: Bytes = b"*/*.log"
}

effects LogWriter = FsOpenAppend<Logs>, FsAppend<Logs>, FsClose<Logs>
```

The host supplies an `AppendDir<Logs>`. This value is a *capability*.
It holds access to one directory and permits opening matching existing
files for append. Only the trusted host can issue the initial grant.
Writing a declaration in source gives the program no access by itself.
The host can refuse the request or grant a narrower set of paths.

The scope name identifies a policy. Two directories with the same
policy can still point to different locations. Use distinct named
scopes when callers must distinguish them. Keep scopes distinct even
if their pattern strings happen to match.

### The caller chooses a path

```text
type LogError = OpenError | FinishError<Unit, WriteError, CloseError>

fn record(logs: &AppendDir<Logs>, name: &[u8], data: &[u8])
    -> Result<Unit, LogError> needs LogWriter {
    let mut file = logs.openAppend(name)?
    let written = file.append(data)
    let closed = AppendFile.close(move file)
    Ok(finish(move written, move closed)?)
}
```

`openAppend` returns an `AppendFile<Logs>` on success. Its operations
allow append and close. Opening a missing file fails. Creating a file,
overwriting existing bytes, truncating, deleting and renaming would
require separate permissions. The caller must [close](0019-cleanup-ownership.md)
the owner even on write failure. [`finish`](0018-finish.md) preserves
both errors. Earlier examples such as [`searchFile`](0018-finish.md)
use `Fs` as shorthand. Use scoped operations in new file APIs.

The example assumes host operations that need no Alunan allocation.
An implementation that allocates must expose its allocator and
[memory effects](0028-resource-effects.md).

### The caller chooses a file

If grep always writes to one log, open it once outside the loop.
Let the handler borrow just that file.

```text
fn appendHit(file: &mut AppendFile<Logs>, data: &[u8])
    -> Result<Unit, WriteError> needs FsAppend<Logs> {
    file.append(data)
}
```

The caller retains the close obligation. The helper has no directory
with which to choose a second path. An `Output` handler built on this
helper adds `FsAppend<Logs>` where the caller installs it.

```text
handle report(line, pattern) with LogOutput(&mut file)
```

An in-memory handler that copies into an existing byte array can
satisfy `Output` without any filesystem effect. A handler that accesses
the host filesystem must propagate the actual host operations,
including through nested handlers and callbacks. An ordinary handler
cannot erase those operations. This is the same rule we use for
[allocation and release](0028-resource-effects.md).

[ADR 0030](0030-generic-scopes.md) lets a handler carry the caller's
scope through a generic parameter.

## What the pattern means

For a first Unix experiment, check raw relative path bytes. Use the
directory handle as the starting point. Let each `*` in this pattern
match one or more bytes except slash and NUL. Forbid a leading dot
in either component. Match the suffix exactly, including case.
Do not normalize input or support recursive `**` yet.

| Name | Name check |
| --- | --- |
| `api/today.log` | Accept |
| `today.log` | Reject, missing directory |
| `api/old/today.log` | Reject, extra directory |
| `api/config.toml` | Reject, wrong suffix |
| `../today.log`, `/api/today.log`, `api/.hidden.log` | Reject |

Check a literal at compile time when the path rule is known. Reject
`logs.openAppend(b"api/config.toml")` for `Logs`. A helper taking
`name: &[u8]` may receive a name from the command line. Use the
same matcher in the host and return
`OpenError.Denied` on a mismatch. The compiler need not evaluate callers
to discover constants across function boundaries.

Even an accepted literal requires a host check. Resolve the name
relative to the granted directory as part of opening the file.
Reject symbolic links in every component and mount crossings.
Only return an append handle for a regular file. Refuse the operation
if the host cannot enforce the policy. Never check a resolved string
and reopen the original path.

The promise covers the name used at open time. Another name can refer
to the same file, and a later rename leaves the handle attached to it.
The [research and rename experiment](../research/scoped-io.md) show
the limits of name-based policies. Foreign code and unrestricted host
APIs require separate controls. A scoped signature alone cannot
sandbox a process.

## Aliases and alternatives

Expand `effects LogWriter` to the three listed effects before checking
a call. Each member describes a possible operation. A function can
use any subset. An alias grants no handles and installs no handlers.
Reject cycles. Search for `LogWriter` when reviewing a change to the
alias, since widening it changes every user's contract. Prefer the
single effect on `appendHit`.

The inline form `needs FsWrite("*/*.log")` puts the pattern on every
signature. It still needs a directory grant and a definition of write.
We could use `FsAppend("*/*.log")` for one-off rules. That would give
the same policy two spellings for an agent to search.
A named scope costs a lookup but gives reviewers one place to find
policy changes. Start with exact scope identity. A narrower pattern
does not automatically satisfy a different scope. That avoids asking
the type checker to prove that one glob includes another.

## Checks for the prototype

1. Reject `file.truncate()` on an append handle and reject opening
   a second file in `appendHit`. Adding an effect alone must never
   create a capability.
2. Run the table through literal and runtime checks. Pass a valid name
   outside the host's narrower grant and expect denial. Check that a
   missing file stays missing and that an existing log keeps its prefix.
3. Reject a symlink to another file inside the directory as well as one
   pointing outside. Repeat with a symlink in the first component.
4. Accept an in-memory handler under an empty effect set. Replace it
   with `LogOutput` and report the missing `FsAppend<Logs>`. Repeat
   through a callback and with another scope using the same glob.
5. Fail both append and close. Expect one close attempt and
   `FinishError.Both`. Check the same behavior with the alias expanded.

## Effect sets in the compiler

Search for `PrintWith` in [the output example](../../tests/programs/effect-sets.alu).
Follow `Growth<S>` to the two storage permissions. `LogWriter` includes
`Terminal` twice, once through `Output<Bytes>`. Both references name the
same permission. The program still has to install `Console` for
`Emit<Bytes>` and pass the allocator explicitly.

The [resolver](../../src/adr_0029_scoped_io.rs) checks every alias,
including unused declarations. It rejects cycles and expands the
members before checking handlers and calls. An alias can take several
named arguments. `Growth<A>` and `Growth<B>` stay distinct when the
caller supplies different allocator identities. Overlapping aliases
share one provider per resolved effect. Repeating an effect twice
directly in `needs` still reports a duplicate.

Run `cargo test --locked effect_sets`. Adding `Reset` to `LogWriter`
makes the call to `report` fail. Writing the expanded permissions by
hand produces identical C. The example uses an in-memory string and
standard output. It does not exercise filesystem grants.

Search for `Save<Y, X>` in [the transfer example](../../tests/programs/effect-transfer.alu).
It expands to `Transfer<X, Y>, Free<Y>`. The helper needs `Free<X>`
to release the local string and `Alloc<Y>, Free<Y>` to build its
replacement. Reversing the arguments makes `String.concat` fail to
type check. Run `cargo test --locked effect_transfer` to check the
diagnostic and compare the generated C with the explicit permissions.
With four bytes in the arena, the local string fails before the saved
allocator receives a request. With five, it receives one request for
five bytes. The caller releases those bytes even if output fails.

## Executable name checks

Search [the Alunan matcher](../../tests/programs/scoped-paths.alu) for
`implements PathPolicy`. `Logs` accepts `*/*.log`. `Audit` requires
`security/*.log`. The library compares two components. Each component
can have one wildcard. Every wildcard consumes at least one byte.
A second wildcard in the same component fails the match.

Run `cargo test --locked scoped_paths`. The [Rust comparison](../../src/adr_0033_checked_paths/unix.rs)
uses the directory and stem rules in [the Dafny model](../research/log-path.dfy).
It substitutes all 256 byte values at 23 positions in two paths and
checks 484 combinations of directory, stem and suffix. All 6,372
cases agreed. The interpreter would fail the test on any guest
allocation. The native test checks the number of matcher calls and
compares output bytes and status on 12 inputs, including invalid UTF-8.

The literal `b"api/hits.log"` needs no runtime match. A write that
[invalidates a checked view](../../tests/programs/scoped-path-stale.alu)
fails at the write. This program reports names on standard output.
It has no directory grant and opens no files.

## Borrowing a file from a trusted host

In [append-handle.alu](../../tests/programs/append-handle.alu), search
for `LogOutput`, `appendHit` and `LogWriter`. The caller lends a file
to the handler. Installing the handler requires `FsAppend<Logs>`.
[Changing only the permission](../../tests/programs/append-handle-policy.alu)
to `FsAppend<Audit>` fails even though both policies use `*/*.log`.
The compiler checks the nominal policy and the exclusive borrow before
either execution path runs.

The host chooses an already open file and retains the close obligation.
It must supply the correct append operation for each parameter in
declaration order. The interpreter accepts byte writers through
`command_with_grants`. In generated C, define `ALUNAN_EMBEDDED` and
call `alunan_command` with a `Writer` for each handle. A writer must
consume the bytes during the call. It may fail after a partial write.
The [test host](../../tests/append_host.c) opens an existing test file
for append. The guest sees neither the path nor the descriptor.

The standalone commands supply a writer that returns `WriteError` on
every request. An effect declaration alone grants no filesystem access.
The program chooses how to handle that error. The host can also lend a directory as described below.

Run `cargo test --locked scoped_io_`. Both engines preserve the original
prefix, append raw bytes without adding a newline and stop at the first
failure. The host can still write after every return. Native tests run
under the address and undefined behavior sanitizers.

## Opening and closing a file

Search [open-append.alu](../../tests/programs/open-append.alu) for
`record`. The caller lends a directory. Only a successful open gives
`record` a file to close. The write returns a result that survives
the close. The caller can distinguish a failed open, a failed write,
a failed close and both failures. For now the program declares the
fieldless variants `OpenError.Denied` and `CloseError.Failed`.

[open-handler.alu](../../tests/programs/open-handler.alu) moves the
success payload out of a match and lends the file to a handler.
The borrow ends before close. On either close outcome the handle is
consumed. In [open-leak.alu](../../tests/programs/open-leak.alu), the
`?` on the write could return before close. The diagnostic marks all
three sites.

The compiler checks literals, including immutable local bindings.
A dynamic name must match the policy before the host sees it.
Both forms still require the host to approve each open. The
[interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
takes borrowed writers and directories in separate lists, each in
parameter order. The [native interface](../../src/adr_0039_native_backend/directory.c)
takes them in source order. The host must keep each callback context
valid until close and consume the path during the open call. A
standalone command grants no directories by default.

Run `cargo test --locked scoped_io_open`. The [native test host](../../tests/directory_host.c)
maps one name to an existing append descriptor and duplicates it for
the guest. It never passes guest bytes to an operating system path
lookup. This tests a narrower grant, byte preservation and close
counts under both sanitizers. The interpreter fails the test on any
guest allocation.

## Native directory grants

Can a command append to `api/alias.log` if it points to `today.log`
in the same directory? Search for `managed_directory_reports_lookup_failures`
in [the package tests](../../tests/packages.rs). Both `api/alias.log`
and `link/today.log` pass the name check. The [native lookup](../../src/adr_0071_host_environments/files.c)
rejects both links. Opening `api/today.log` directly preserves `old`
and appends `record` plus a newline.

Run `cargo test --locked --test packages -- managed_directory interrupted_file_close`.
Follow `open_regular` to the descriptor checks and read the
[launcher's obligations](0120-managed-directories.md#decision) for
mounts and file types. If Linux lacks `openat2`, the lookup returns
`OpenError.Unsupported`. Only the [Linux test fixture](../../tests/library/file-errors.sh)
falls back to a supplied descriptor to test sync and close.

To enumerate names, [walkDir](0189-directory-walk.md) requires three
separate grants. An append grant alone cannot list the directory.
Run `cargo test --locked --test packages directory_walk` for missing
grants, a substituted link and release of both cursors.
