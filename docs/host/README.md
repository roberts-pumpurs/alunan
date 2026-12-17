# Building the standard library against a host

Start with the [effect, grant and capability registry](registry.md).
It defines every host name and lists the permitted uses of each
capability class. Look up a name there before adding a binding.

Proposed specification. Only the existing [compiler checklist](../implementation.md)
describes current support. Start with this question. Can a grep handler
append a match to a log without opening another file or syncing storage?

Search for `appendHit` in [scoped I/O](../adr/0029-scoped-io.md).
Its borrowed AppendFile and FsAppend permission suffice. Adding a sync
requires FsSync. Opening another file needs both FsOpenAppend and a
directory capability. Follow the grant to learn whether the host can
provide those guarantees on the selected target.

[Core by default](../adr/0070-core-by-default.md) applies on every
target. The profiles below describe available operations. Follow
[host resolution](../adr/0071-host-environments.md) to determine which
ones a specific executable includes and which grants it needs.

## Full specification

The twelve requests describe the first implementation milestone. The
following contracts cover the entire pinned inventory, including calls
that only a runtime or privileged host can make.

| Target | Find an entry | Determine what Alunan permits |
| --- | --- | --- |
| Darwin BSD | [455 non-stub declarations](darwin-bindings.md) | [Native rules](native-operations.md) and [effect selection](native.md) |
| Darwin Mach | [Trap indices](darwin-slots.md#mach) | [62 named entries and separate arm64 dispatch](mach-contracts.md) |
| Linux | [358 distinct non-stub names across both ABIs](linux-bindings.md) | [Native rules](native-operations.md) and [effect selection](native.md) |
| WASI | [358 call shapes across three versions](wasi-signatures.md) | [Versioned contracts](wasi-contracts.md) |

Use [the library protocols](protocols.md) for multi-call behavior,
including publication, network progress, cancellation, child ownership
and shared memory. The 245 native rules group related operations.
A rule that selects a more specific effect gives no blanket permission.
Every unassigned number, rejected variant and unavailable target has
a defined refusal. No profile exposes a general syscall escape hatch.

## First implementation milestone

1. Review [Darwin](darwin.md), [Linux](linux.md) and [WASI](wasi.md).
   Each profile pins its sources, records the inventory, selects bindings
   and specifies refusals.
2. Apply the [shared contracts](contracts.md) to each binding.
3. Build [standard library functions](library.md) out of those calls.
4. Use the [acceptance plan](verification.md) before enabling a target.

## Coverage

| Baseline | Review unit | Inventory |
| --- | --- | --- |
| macOS arm64, pinned XNU | 558 BSD slots, 128 Mach indices and separate arm64 dispatch | [Darwin entries](darwin-slots.md) |
| Linux v6.12 | 375 native x86_64 rows and 318 native arm64 rows | [Linux entries](linux-slots.md) |
| WASI 0.2.12 and 0.3.3 | 181 and 132 explicit WIT callables, respectively | [WASI declarations](wasi-inventory.md) |
| Historical WASI snapshot-01 | 45 WITX exports, historical profile | [Snapshot](wasi-inventory.md#historical-snapshot-01) |

These counts describe the selected source files. A slot can be a stub.
Several slots can implement one request. A single device control or
message can address an open-ended protocol. A clock read can avoid a
kernel transition. The finite set the compiler checks consists of the
requests Alunan exposes. The profiles deny every unlisted direct binding.
The runtime, launcher, system libraries and host implementations remain
trusted. Process startup, kernel scheduling and page faults fall outside
the function's requests. [Allocation](../adr/0004-allocation.md) inside a
binding still counts. Preallocate bounded scratch or declare the effects.

## Target selection for the first milestone

| Required operation | Darwin arm64 | Linux x86_64 and arm64 | WASI 0.2.12 and 0.3.3 |
| --- | --- | --- | --- |
| Stdin.read, Stdout.write and Stderr.write | Granted streams | Granted streams | Granted binary streams |
| FsOpenRead and FsOpenAppend | Conditional on verified flags and tree | Conditional on openat2 and tree | Excluded |
| FsRead, FsAppend, FsSync and FsClose | Qualified file handles | Qualified file handles | Excluded |
| WallNow and MonoNow | Public clocks | Public clocks | Versioned clock imports |
| Entropy | getentropy | getrandom | Secure random import |

Darwin and Linux also support [writeWhenReady](../adr/0171-task-output.md)
on stdout and stderr. WASI supports only direct writes.

A file operation on a supplied handle remains usable when opening paths
is unavailable. A missing runtime guarantee fails grant acquisition.
A statically excluded operation fails target checking. Keep allocator
requests under [resource effects](../adr/0028-resource-effects.md).
An arena can satisfy them without any OS request.

## Baselines and specializations

Use the narrowest operation whose preconditions the provider can prove.
Choose a specialization when the caller needs extra authority. Author
judgment enters when choosing what to request. The checker enforces the
declared permissions and the host enforces the resource contract.

| Situation | Baseline promise | Rule for stronger claims |
| --- | --- | --- |
| stdout redirected to a pipe or socket | Stdout writes the granted stream regardless of destination | A policy forbidding network sinks must constrain the launch grant too |
| Read a regular file on a remote mount | FsRead requests bytes through that handle | A local-only profile requires host-proven local storage. Deny unknown provenance |
| Explicitly read through a remote service | No implicit network client in FsRead | A remote handler must propagate its transport effects and hold the endpoint grant |
| Device control | Regular-file grants exclude devices | Admit individual reviewed commands with typed arguments and a device grant |
| Shared writable memory | Ordinary byte slices cannot originate from a shared external mapping | Require explicit shared access operations or reject the mapping |
| Execute another program | No spawn in the first milestone | A spawn grant must constrain executable and inherited authority. Child actions require separate enforcement |

A redirected stream remains Stdout. Declaring a hypothetical local-only
stdout without validating the sink would give a false guarantee. Where
the same grant can reach several destinations, require the union of
possible direct operations or split the grant before issuing it.
No baseline promises absence of all downstream physical consequences.
