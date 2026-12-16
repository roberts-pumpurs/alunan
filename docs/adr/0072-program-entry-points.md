# 0072. Call one root main with explicit launch inputs

Status: Proposed

## Context

Which function reads stdin? Who decides that a miss means exit status 1?

```sh
rg -n 'fn main|argv\[|Ok\(false\)|with StandardInput|visitLines' examples/{line,stream,grep}.alu
rg -n 'Stdin.read|visit\(|pending' src/library/visitLines.alu
target/debug/alunan explain --host examples/line.alu
```

[Line](../../examples/line.alu) checks the pattern before it calls
[visitLines](../../src/library/visitLines.alu). Follow the bound
callback to see which handler receives a match. [Stream](../../examples/stream.alu)
installs its own input handler and reads through that handler.
Both commands map a miss to 1 in source.

Earlier runners inferred a loop from the parameter types. They could
even run `report` when `main` was absent. One explicit call costs each
command a few lines of argument and result handling. It also lets a
reader find every read by following calls from the root.

## Decision

Require one function named `main` declared directly in the
[selected binary root](0068-packages.md). Call it once per launch.
The smallest complete program uses [core alone](0070-core-by-default.md).

```text
fn main() -> Unit {
}
```

A library needs no entry. A function named `main` in a library or
child module has no startup role. An import or re-export cannot select
an entry. The root function can be private. A normal call to it follows
ordinary call rules and supplies no new resources.

Use the same rule for a standalone executable file. Keep source-only
checking available for standalone files without an entry. Require an
entry when checking a declared binary or building or running an
executable. Diagnose missing, duplicate and incompatible entries at
the selected root before linking.

### What the signature requests

Read the parameters to find required launch inputs. Read `needs` to
find the operations the body can request. The two lists answer
different questions. Passing a directory provides a particular source
of authority. Declaring an open effect alone cannot supply one.

```text
use alloc::Allocator;
use std::io::{Stdin, Stdout};

fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int
    needs Stdin, Stdout, Stall, Alloc<A>, Free<A> {
    runGrep(argv, alloc)
}
```

`runGrep` is application code. It installs the input and output
handlers and maps work errors to statuses. A version that writes
diagnostics through stderr must import and declare Stderr too.
The runner neither validates a grep pattern nor reads a line.

Accept any subset of the following inputs in declared order, including
none. Parameter names are local names. Renaming one cannot select a
different resource.

| Parameter shape | Source and obligation |
| --- | --- |
| `&[Bytes]` | Borrow the launcher's immutable argument list for this invocation. |
| `&mut Allocator<A>` | Borrow one explicitly supplied allocator with a fresh [allocator identity](0027-allocator-identity.md). |
| Borrowed capability such as `&ReadDir<ConfigOnly, G>` | Borrow a matching initial grant under a fresh [grant identity](0031-grant-identity.md). Require exclusive access for a mutable borrow. |
| Owned startup resource such as a board's peripheral set | Transfer a value that the selected startup interface explicitly offers by move. The application assumes its ownership obligations. |

A launch interface lists the inputs its provider can actually supply,
their resolved types, policies and allowed passing modes. Match each
parameter to exactly one compatible input after expanding aliases.
Check against the original declaration identity. A lookalike application
type cannot request a trusted input. Reject missing, ambiguous or reused
slots. Never match by argument position alone, choose the first of two
directories, or construct arbitrary structs by filling their fields.

For example, distinguish two log roots with separate nominal policies
when their roles differ. If they share a policy and the application
must choose between them, the embedding can instead supply one named
aggregate with explicit fields. Its constructor belongs to the provider.
Follow the field selections in the root to see which helper gets each
directory. Repeated use of one grant goes through one binding.

Allow generic parameters only for identities introduced by initial
resources. The launcher binds each identity once per invocation. Reject
an unconstrained type, policy or effect parameter. Never infer that two
independent resources have equal identities. Erase the static evidence
under [ADR 0032](0032-compile-time-enforcement.md).

### Arguments and services

The argument parameter requests the launcher's Arguments service.
Acquiring the snapshot belongs to the entry adapter. Passing the
already borrowed slice through a helper adds no effect. Report
Arguments as a launch requirement even if the body ignores the slice.
A separate call to query the environment still needs its own declared
effect. Omit argument acquisition entirely for a parameterless program.

Reject the parameter at check time if the profile lacks Arguments.
For example, the [first WASI milestone](../host/wasi.md#first-milestone-admission)
excludes the environment interface. A parameterless command still
works. A later profile can admit get-arguments independently of
get-environment. Never substitute an empty list for a missing binding.

Preserve order, empty arguments and the host's supplied first element.
Do not invent an executable name when the host omits it. Native Unix
arguments retain their bytes. WASI strings use UTF-8 bytes. Code that
needs text validates it. The adapter owns the argument storage through
the call. Use borrowed host storage or bounded startup scratch. If the
adapter needs an application allocator, require it explicitly and
account for its effects. Never install a heap to convert arguments.

Resolve service effects through the [host environment](0071-host-environments.md).
A program requesting only Stdout needs no argument list, global context
or allocator. A spare effect in a declaration supplies no resource.
Reject unhandled user effects, [raises](0049-typed-raise.md) and
[panics](0048-panic-recovery.md) at the boundary. A command can install
handlers in source. An embedding can satisfy an explicitly declared
service interface. No exception escapes into a foreign calling convention.

### Results and exit status

Use three entry result types. Keep richer results in ordinary functions
and convert them at the root. This costs a match expression but makes
error handling, diagnostics and the meaning of each exit code searchable.

| Result | Meaning |
| --- | --- |
| `Unit` | Normal success, equivalent to status 0. |
| `Int` | A command status in 0 through 255. Validate the range before conversion. An invalid value is an entry failure. Never truncate or wrap. |
| `Never` | The entry cannot return normally. No status conversion follows it. |

See [signed command results](0122-signed-status.md) for the target
width and the native and WASI boundary checks.

An application returning `Result` or `Bool` needs an explicit wrapper.
For grep, map a match to 0, a miss to 1 and an error to 2. A different
application can treat a false result as success. Returning a status
requires neither ProcessExit nor a diagnostic write. An explicit
[abort](0047-abort.md) remains visible in the contract.

Follow [ADR 0046](0046-never.md) for a permanent event loop. An entry
that can return on shutdown or keep running needs
[Stall](0045-termination.md). A permanent loop alone does not require
Stall on an entry returning Never. Continue checking every operation
inside it.

### Who calls main?

The source entry has an Alunan signature. A target adapter owns the
external ABI, supplies inputs and translates completion. No source
function needs to know native calling conventions or component lowering.

| Environment | Invocation | Completion |
| --- | --- | --- |
| Native command | The process startup adapter calls main once. | Return the validated status after cleanup. Map launch, invalid status or adapter cleanup failure to 2, preserving the pilot's distinction between a miss and an error. |
| WASI command | Each [cli/run invocation](../host/wasi-contracts.md#commands-and-standard-handles) gets fresh loans. The 0.3 adapter drives async completion. | Return success for 0 and unit failure otherwise. Never import process exit merely to preserve a numeric code. |
| Bare metal | The board startup adapter calls main once after reset and initialization. | Require Never unless the board explicitly defines a completion action for the declared result. Never invent a reset or idle loop. |
| Simulation | The test launcher calls the selected simulation root once per scenario with its own inputs and handlers. | Preserve the status or launch failure for assertions. Report a test timeout separately from a normal return. |

Treat each restart as a new invocation. Refuse overlapping invocations
when they would alias exclusive inputs. A reusable component with
multiple exported methods is a library with an explicit export interface.
It does not run a hidden command entry on import.

### Startup and cleanup

1. During checking resolve the root, result type, input slots and
   provider contracts. Explain a mismatch using the parameter, expected
   type and available inputs. Do not acquire a live resource.
2. Before entry, validate the required services and prepare the requested
   inputs. Hold all provisional owners until setup succeeds. On failure
   call no application code and unwind acquired resources in reverse
   acquisition order. Preserve setup and cleanup failures together.
3. At invocation, transfer owned inputs once and lend borrowed inputs
   until completion. Never retain a second owner for a moved peripheral.
   The application must discharge its obligations on every returning
   path. Reject escaping a loan or grant identity through stored state.
4. On return, finish [source cleanup](0052-defer.md) before releasing
   the launcher's loans and resources. Preserve the application result
   and teardown failure together for the launcher, following
   [finish](0018-finish.md). A command adapter reports failure if
   teardown fails even after an application success. Do not print an
   error through an undeclared application stream.
5. Nothing after a nonreturning call can release an owner. A permanent
   loop may keep using its board resources. Abort, reset and external
   termination give no promise of orderly cleanup.

Include the entry adapter in `alunan explain --host`. Show launch inputs,
their ownership modes, startup-only requirements, application effects
and result conversion separately. Account for startup storage and
external imports even when the application body uses only core.

## Prototype evidence

The [module resolver](../../src/adr_0067_modules.rs) preserves the
name `main` only for a binary root. The [entry check](../../src/adr_0072_program_entry_points.rs)
rejects duplicate argument lists and allocators. It names the
parameter when a device needs an exclusive borrow. The [CLI](../../src/adr_0058_tooling_defaults.rs)
can check a standalone helper file without an entry. Building a
command from that file fails before linking.

[Grep](../../examples/grep.alu) declares [standard error](0125-standard-error.md)
for diagnostics. [Capture](../../examples/capture.alu) reads lines
without requesting stdout. The [package tests](../../tests/packages.rs)
call a library function named `main` with a Boolean. Importing that
function alone cannot launch the binary. Run
`cargo test --locked pattern_commands` to check byte arguments, empty
lines, errors and releases after short reads.

The prototype lends [board devices](0124-device-loans.md). It has no
owned peripheral transfer at launch. A native process status still
loses the original application result when launcher cleanup fails.
See [directory inputs](0121-directory-inputs.md) for the release order.

## Checks for the prototype

1. Run the empty entry with core alone. Observe one invocation, status
   zero and no argument, stream or allocator acquisition.
2. Declare a library helper named main and a binary with only an imported
   main. Accept the library and diagnose the binary. Repeat with report.
3. Pass an empty argument and non-UTF-8 Unix bytes. Preserve both.
   Verify that an argv-only program shows Arguments at launch and no
   ambient environment grant.
4. Rename a directory parameter. Preserve its binding. Supply two
   indistinguishable candidates and require an ambiguity diagnostic.
   Reject a second mutable borrow of one startup input.
5. Fail preparation of the last input. Observe reverse cleanup and zero
   application calls. On success move one owner into the application
   and verify exactly one release on a returning path.
6. Reject argv under the initial WASI profile. Exercise statuses -1, 0, 1, 2, 255 and 256. Reject conversion of
   both out-of-range values. Preserve native status 2 and verify WASI
   unit failure without an exit import.
7. Run two simulated launches with fresh input storage. Reject a loan
   retained across launches. Reject a returning firmware entry when
   the startup interface has no completion action.
8. Feed two lines to the migrated grep. Expect one main invocation,
   two line decisions and the same output and status as the pilot.
