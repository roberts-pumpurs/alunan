# Effects and capabilities

```alu
use issue_auth::issue;
use std::random::Entropy;
use std::time::MonoNow;

fn main(argv: &[Bytes]) -> Int needs Entropy, MonoNow {
    let mut reader = [0u8; 31];
    let mut editor = [0u8; 31];
    match issue(&mut reader, &mut editor) { Ok(_) => 0, Err(_) => 1, }
}
```

Remove `Entropy` from `needs` in this [minimal caller](../../tests/conformance/effects/declarations.py).
The call fails checking with `issue requires Entropy`. Handling `Err` decides the exit status.
It cannot supply a random source.

## Check the session caller

From the repository root, check the [full caller](../../examples/issue-auth/tests/caller/src/main.alu).

```sh
(cd examples/issue-auth/tests/caller && alunan check --locked)
(cd examples/issue-auth/tests/caller && alunan explain --host --locked)
```

Expect a silent check and a host report. Neither command issues a session.

## Service declarations and calls

```alu
fn visit(pattern: Bytes, line: Bytes) -> Result<Bool, WriteError> needs Stdout {
    handle report(line, pattern) with Terminal
}
```

In [line.alu](../../examples/line.alu), `report` requests `Output`.
The local handler supplies it, but `Terminal.line` requests `Stdout`.
[Remove it from `visit`](../../src/adr_0001_typed_effects/tests.rs) and the checker rejects the handler.

* An [effect declaration](../adr/0001-typed-effects.md) lists operations. `use` brings names into scope.
* [`needs`](../adr/0007-explicit-effects.md) lists what callers must supply. Omit it for an empty set. This holds for public and private functions even when an input skips the call.
* The [session library](../../examples/issue-auth/src/lib.alu) can reject a short buffer before requesting either [service](../../src/adr_0071_host_environments/services.alu). Its `authorize` function needs only `MonoNow`.

### Allocation is an effect

```alu
fn build<A>(alloc: &mut Allocator<A>, valid: Bool) -> Result<Buffer<A>, BuildError>
    needs Alloc<A>, Free<A> {
    let mut buffer: Buffer<A> = Buffer.empty();
    errdefer Buffer.free(move buffer, alloc);
    appendGrowing(&mut buffer, b"sent", alloc)?;
    if !valid { return Err(BoundsError); }
    Ok(move buffer)
}
```

In [owned-result.alu](../../tests/programs/owned-result.alu), `alloc` identifies the allocator.
`Alloc<A>` allows growth and `Free<A>` allows release. Try removing `Free<A>`.
The function needs it even when the caller passes `true`.
See [cleanup on error](ownership.md#deferred-cleanup).

## Static rejection

Keep the imports and change one signature in a scratch copy.

| Edited signature | Rejected expression | Primary message |
| --- | --- | --- |
| `issue` without `Entropy` | `Entropy.fill(&mut keys)` | `Entropy.fill requires Entropy` |
| `issue` without `MonoNow` | `MonoNow.now()` | `MonoNow.now requires MonoNow` |
| `main` without `Entropy` | `issue(&mut reader, &mut editor)` | `issue requires Entropy` |
| `main` without `MonoNow` | `issue(&mut reader, &mut editor)` | `issue requires MonoNow` |

`alunan check --json --locked` exits 1. [Related labels](../adr/0700-check-diagnostics.md) point to the incomplete signature and imported declaration.

## Host bindings

```text
main -> issue -> Entropy.fill
```

[`alunan explain --host`](../adr/0071-host-environments.md) shows one `request` path per operation and the [target implementation](../../src/adr_0071_host_environments/bindings.rs) under `binding`.
Both `issue` and `authorize` read the clock. Expect one path to `MonoNow.now`.

```sh
(cd examples/store && alunan explain --host --locked --bin commit)
```

For the [store command](../../examples/store/src/bin/commit.alu),
`launch` lines name two directory inputs. The report describes the
required grants without opening either directory.

## Native directory grants

[Run a one-byte file reader](../system-effects.md) with and without a grant,
then compare the two directory inputs below.

```alu
use crate::policy::Store;
```

The [policy](../../examples/store/src/bin/policy/mod.alu) permits only `store.log`.
The launcher selects a directory by [mode and policy name](../adr/0121-directory-inputs.md).

| Borrow in `main` | Open effect | Launch key |
| --- | --- | --- |
| `readDir: &ReadDir<Store>` | `FsOpenRead<Store>` | `ALUNAN_DIR_READ_Store` |
| `appendDir: &AppendDir<Store>` | `FsOpenAppend<Store>` | `ALUNAN_DIR_APPEND_Store` |

Remove `FsAppend<Store>` while keeping both directory parameters. The [store cases](../../tests/conformance/effects/grants.py) report `commit requires FsAppend<Store>`.

Supply each root as [`managed:/absolute/directory`](../adr/0120-managed-directories.md).
[Commit](../adr/0620-store-commit.md) requires a stable, preexisting file and one writer. The launcher must point both grants at the same file.

| Native case | Observable result |
| --- | --- |
| Omit either or both grants, or supply a bare append path. | `commit` exits 2 without reading stdin. |
| Grant a read root with a valid log and an append root without one. | `commit` reads the whole frame and exits 2. The log stays absent. |
| Grant both modes on the live root. | `commit` exits 0 and appends the frame only to the live log. |
| Give [`replay`](../../examples/store/src/bin/replay.alu) only the append grant, or a read root where `store.log` is a symlink. | It exits 2 with empty stdout. Both logs stay unchanged. |

```alu
use crate::policy::Archive as Store;
```

Try this import in `replay`. The alias still selects `ALUNAN_DIR_READ_Archive`.
With both grants, both versions print 43 bytes and exit 0.
Check the last value. The archive returns `ff 00` and the live log returns `00 ff`.

## Run the conformance cases

From the repository root, run the [effects suite](../../tests/conformance/effects/run.py).

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/effects/run.py
```

Session checks are static. [Directory inputs](../../src/adr_0071_host_environments/mod.rs) select native execution even with [`alunan run`](../../src/adr_0058_tooling_defaults.rs).
[Managed lookup](../adr/0120-managed-directories.md) needs macOS 27 or later with the required SDK flags, or Linux with `openat2`.

[Language reference](README.md) · [ADR 1202](../adr/1202-effect-conformance.md)
