# Effects and capabilities

This chapter of the [Alunan language reference v1](README.md) covers
service requests and native directory grants. The compiler remains
experimental. [ADR 1202](../adr/1202-effect-conformance.md) traces the
checks for each.

## Check the session caller

Run these commands from the repository root with `alunan` on your path.

```sh
(cd examples/issue-auth/tests/caller && alunan check --locked)
(cd examples/issue-auth/tests/caller && alunan explain --host --locked)
```

The first command checks the [caller](../../examples/issue-auth/tests/caller/src/main.alu)
and exits 0 without output. The second reports how the target would
supply the requested services. Neither command issues a session.

## Service declarations and calls

An [effect declaration](../adr/0001-typed-effects.md) lists the operations
a service offers. A `use` declaration brings a name into scope. For
example, `use std::random::Entropy;` lets the [session library](../../examples/issue-auth/src/lib.alu)
name the [service](../../src/adr_0071_host_environments/services.alu)
that offers `fill`.

A function's [`needs` clause](../adr/0007-explicit-effects.md) declares
the effects it can pass to its caller. Omitting `needs` declares an
empty set. Public and private functions follow the same rule. Each
caller must supply the callee's required services, even when a particular
input would skip the request.

* `issue(reader: &mut [u8], editor: &mut [u8])` declares
  `needs Entropy, MonoNow`. It can return `IssueError.BufferSize`
  before either `Entropy.fill` or `MonoNow.now`.
* `authorize(sessions: &Sessions, field: Bytes) -> Role` declares
  `needs MonoNow`. It checks the time without drawing new bytes.
  The private helper `denied` calls `authorize` and declares `needs MonoNow`.
* `main(argv: &[Bytes]) -> Int` calls `issue` and declares both services.
  Matching on `Err` handles a failed result. The call still needs both
  services.

A [local handler](../../examples/line.alu) can supply a user-defined
effect. In `visit`, `handle report(line, pattern) with Terminal` supplies
`Output`. The handler's `line` method needs `Stdout`, so `visit` declares
`Stdout`. See the [handler checks](../../src/adr_0001_typed_effects/tests.rs)
for the rejection when `visit` omits it.

## Static rejection

The [declaration cases](../../tests/conformance/effects/declarations.py)
check a minimal caller against a private copy of `issue_auth`. Both
functions initially declare both services. Each edit removes one service
from one signature and keeps the imports.

| Edited signature | Rejected expression | Primary message |
| --- | --- | --- |
| `issue` without `Entropy` | `Entropy.fill(&mut keys)` | `Entropy.fill requires Entropy` |
| `issue` without `MonoNow` | `MonoNow.now()` | `MonoNow.now requires MonoNow` |
| `main` without `Entropy` | `issue(&mut reader, &mut editor)` | `issue requires Entropy` |
| `main` without `MonoNow` | `issue(&mut reader, &mut editor)` | `issue requires MonoNow` |

`alunan check --json --locked` exits 1 for each edit. The
[related labels](../adr/0700-check-diagnostics.md) identify the
incomplete signature. At the package boundary they also identify
the declaration of `issue`.

## Host bindings

[`alunan explain --host`](../adr/0071-host-environments.md) starts at
the selected `main`. A `request` line gives one reachable call path
per host operation. The session report shows `main -> issue -> Entropy.fill`.
Both `issue` and `authorize` read the clock, but the report shows only
one path to `MonoNow.now`. A `binding` line names the target implementation.
The [native bindings](../../src/adr_0071_host_environments/bindings.rs)
use the system random source and monotonic clock.

```sh
(cd examples/store && alunan explain --host --locked --bin commit)
```

For the [store command](../../examples/store/src/bin/commit.alu),
`launch` lines name two directory inputs. The report describes the
required grants without opening either directory.

## Native directory grants

A directory capability lets the program use a root in one access mode.
The [`Store` policy](../../examples/store/src/bin/policy/mod.alu)
restricts the relative name to `store.log`. The native launcher selects
each root by [mode and policy name](../adr/0121-directory-inputs.md).

| Borrow in `main` | Open effect | Launch key |
| --- | --- | --- |
| `readDir: &ReadDir<Store>` | `FsOpenRead<Store>` | `ALUNAN_DIR_READ_Store` |
| `appendDir: &AppendDir<Store>` | `FsOpenAppend<Store>` | `ALUNAN_DIR_APPEND_Store` |

The [store cases](../../tests/conformance/effects/grants.py) first remove
`FsAppend<Store>` from `main` but keep both directory parameters.
Checking fails at the call to `commit` with `commit requires FsAppend<Store>`.
The capability alone cannot supply the missing declaration.

Each value takes the form `managed:/absolute/directory`. The prefix
records the [launcher's guarantees](../adr/0120-managed-directories.md)
about the tree. Declaring both effects grants access to neither root.
The native launcher rejects a missing grant before entering Alunan
`main`. An open can still fail after entry, for example if the file is
missing. Append access does not create a file.

[Store commit](../adr/0620-store-commit.md) requires both grants to
reach the same file. The launcher must keep that file stable and exclude
other writers. Two grants with the same policy can point to different
directories.

| Native case | Observable result |
| --- | --- |
| Omit either or both grants, or supply a bare append path. | `commit` exits 2 without reading stdin. |
| Grant a read root with a valid log and an append root without one. | `commit` reads the whole frame and exits 2. The log stays absent. |
| Grant both modes on the live root. | `commit` exits 0 and appends the frame only to the live log. |
| Give [`replay`](../../examples/store/src/bin/replay.alu) only the append grant, or a read root where `store.log` is a symlink. | It exits 2 with empty stdout. Both logs stay unchanged. |

In a copy of `replay`, change `use crate::policy::Store;` to
`use crate::policy::Archive as Store;`. The new policy has the same
pattern. Only `ALUNAN_DIR_READ_Archive` satisfies the changed input.
With both read grants present, both versions exit 0 and print 43 bytes.
The last value is `00 ff` in the live log and `ff 00` in the archive.

## Run the conformance cases

Run the cases from the repository root with `alunan` on your path.

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/effects/run.py
```

The [runner](../../tests/conformance/effects/run.py) uses private temporary
directories. The session cases only check source. The store cases run
a native executable and require [managed directory lookup](../adr/0120-managed-directories.md)
on macOS 27 or later with the required SDK flags, or Linux with `openat2`.
For these [directory inputs](../../src/adr_0071_host_environments/mod.rs),
[`alunan run`](../../src/adr_0058_tooling_defaults.rs) also selects native
execution. The cases make no interpreter or cross-target comparison.
