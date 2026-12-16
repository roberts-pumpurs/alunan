# 0090. Call foreign code under an explicit trust contract

Status: Proposed

Scope: [Language guarantees](../README.md#language-guarantees)

The language checks the contract visible to callers. The toolchain
checks the bridge and resolves [trusted declarations](../0074-trusted-declarations.md).
The [Rust support series](README.md) specifies Cargo integration,
type conversions and code generation separately.

## Context

Can a checksum write a log file even though its only argument is a
borrowed slice? What changes if a crate update adds that write?

```sh
rg -n 'use (foreign|reviewed)|Foreign<|fn checksum' docs/adr/0090_rust_support
rg -n 'Foreign<|FsAppend' docs/host/registry.md
rg -n 'content identity|provider' docs/adr/0074-trusted-declarations.md
```

Follow the imported name to its mode and resolved dependency. For a
reviewed call, follow the admission record to the implementation and
evidence. Searching for `FsAppend` alone misses filesystem access inside
an unreviewed crate. The Rust signature `fn hash(bytes: &[u8]) -> u32`
describes the argument and result. Both a local calculation and one
that logs its input can have that signature.

## Decision

Support **unreviewed execution** and **reviewed execution**. Select
the mode explicitly at the import. Both require a bridge the toolchain
can validate. Review determines which behavioral promises the compiler
can use. A dependency cannot grant itself trusted status.

The examples use a fictional Rust dependency named `checksums`.
The two fragments are separate versions of the same Alunan module.
The syntax is provisional.

### Unreviewed execution

```text
use foreign rust::checksums::hash;

fn checksum(data: Bytes) -> u32
    needs Foreign<rust::checksums>, Abort, Stall {
    hash(data)
}
```

The developer accepts native execution with the process's ambient
authority. The function can allocate through Rust, wait on a lock,
access files, use the network or start work that continues after it
returns. No Alunan handler mediates those actions. The call also
exposes [Abort](../0047-abort.md) and [Stall](../0045-termination.md)
because the default bridge permits termination on panic and cannot
promise termination. Omitting either from a forwarding contract fails.

`Foreign<D>` is a [language effect](../../host/registry.md#language-effects).
It marks entry into unreviewed native code through dependency D.
It has no handler, capability constructor or operation that a user
can intercept. Propagate it through helpers, callbacks, trait methods
and cleanup. A local handler cannot remove it. Only a different
import with a matching review can replace it with a narrower contract.

D denotes the resolved dependency instance. Preserve package source,
version and selected build configuration through aliases and re-exports.
Two names for the same instance refer to one effect. Two versions
remain distinct. An unrelated dependency's effect cannot cover this
call. The identifier tells a reviewer where execution enters foreign
code. It cannot confine execution to that crate's own instructions.

Require the executable root to expose every reachable foreign effect
under the [entry rules](../0072-program-entry-points.md). A library
cannot opt the executable in by linking a dependency. Reject the
program if the selected environment requires all host access to go
through admitted operations. Even a root that declares `Foreign<D>`
cannot override that requirement. In the first design only a native
provider that explicitly supports ambient execution can accept it.

A Rust allocation through its own runtime does not consume an
Alunan allocator grant. The foreign effect covers this unknown
behavior. Reject the call wherever a caller requires proof of no
allocation, no waiting or another internal execution restriction.
Any explicit Alunan allocation in the adapter still requires its
own allocator and declared effects.

### Reviewed execution

```text
use reviewed rust::checksums::hash;

fn checksum(data: Bytes) -> u32 {
    hash(data)
}
```

This example assumes a matching review establishes that the complete
call computes locally, terminates, cannot abort and needs no external
service. An empty effect set alone does not establish a
[nonblocking guarantee](../0081-execution-restrictions.md). Require
separate evidence for every execution restriction the caller relies on.

A reviewed operation can still require effects. For example, an
adapter that appends through a supplied `AppendFile<S, G>` must expose
`FsAppend<S, G>` and preserve the file's loan. The provider must show
how every write goes through that grant. A Rust implementation that
opens a path using ambient authority cannot satisfy this contract
merely by accepting a file argument. Reject the review if it cannot
establish the restriction. The developer can explicitly choose
unreviewed execution where the environment permits it.

Apply [ADR 0074](../0074-trusted-declarations.md#what-admission-records)
to each imported operation. Accept review records from the selected
toolchain's admitted provider set. Crate authors can supply proposed
contracts and evidence. A local annotation, lockfile or passing test
cannot admit them. One admitted function gives no privilege to a
neighboring function in the same crate.

### What changes at an import

| Question | Unreviewed | Reviewed |
| --- | --- | --- |
| Who establishes the argument and result conversion? | The toolchain's checked bridge | The same bridge requirement |
| What must callers declare? | `Foreign<D>`, `Abort`, `Stall` and any other explicit bridge requirements | The admitted contract, including all possible exits |
| Can a caller rely on an allocator, file or execution restriction? | No promise about internal native behavior | Only the restrictions the review establishes |
| What happens when the resolved build changes? | Revalidate the bridge and expose the new identity in the build report | Require a matching admission record before use |

Reject an ambiguous import. Never choose a mode from the caller's
available effects, silently upgrade a call after installing a review,
or downgrade one after a review expires. Changing the mode is a
source change. Check callers again even when the foreign signature
stays identical.

## What every bridge must establish

1. Resolve the public item for the actual target and feature selection.
   Type-check the generated call with the foreign compiler. Reject
   unsupported signatures before linking. Never infer calling
   conventions or layouts from a documentation schema.
2. Agree on representation, alignment, valid values, lengths and
   ownership in both directions. Reject arbitrary pointer casts,
   unsupported lifetimes and foreign construction of Alunan grants.
3. Keep each loan valid through the last foreign access. Enforce
   exclusivity for mutable loans. Reject a boundary that loses a
   cleanup obligation or permits an invocation loan to escape.
4. Prevent unwinding across the boundary. In the initial Rust bridge,
   a panic reaching the boundary terminates the process. Report
   `Abort` unless the admitted contract rules out that path. Never
   promise cleanup after abort or convert it to an ordinary error.
5. Check every additional entry, including initialization, callbacks
   and destruction. Reject unsupported implicit execution. A destructor
   that runs later needs its own contract at its actual release site.

For the first prototype, accept safe, synchronous Rust functions with
a shared byte slice input and a `u32` result. Lend initialized bytes
for the duration of the call and validate the empty slice case.
Return the integer by value. Require no allocation or copy for this
conversion. Keep unsafe Rust entry points, retained pointers, borrowed
results, Rust-owned objects and callbacks unavailable until their
contracts exist. An unsupported operation fails in both modes.

The bridge relies on the foreign implementation upholding its own
language's safety rules, including any unsafe code in its dependencies.
A malicious or unsound native library can violate process memory
safety. Neither mode provides isolation. Use a separate process or
another enforced boundary if the code itself must be contained.

## Admission and build inputs

For a reviewed operation record the resolved item, concrete type
arguments, target ABI, code generation options affecting behavior,
panic strategy, dependency and native library identities, generated
bridge contents and applicable runtime assumptions. Include relevant
build outputs and toolchain versions. Review transitive behavior,
including hooks and failure paths. Reject a trusted operation that
calls an unreviewed dependency unless its contract propagates the
corresponding foreign execution requirements.

Keep the reviewed record separate from the bridge's type check.
A crate update that preserves the function type can still invalidate
a behavioral claim. Invalidate cached admission on any relevant input
change. Report the first mismatched input and its source.

Separate build-time execution from runtime authority. Rust
[build scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html)
and [procedural macros](https://doc.rust-lang.org/reference/procedural-macros.html)
can run during compilation. A runtime `Foreign<D>` declaration cannot
authorize running them on the developer's machine. Identify them
before invoking Cargo steps that execute package code. Apply the
[build execution policy](0098-build-execution.md) before discovery
that would run them during `alunan check`.

For Rust, use API metadata for discovery. The
[Rust Reference](https://doc.rust-lang.org/reference/items/external-blocks.html#abi)
gives the native Rust ABI no stability guarantee. Generate a Rust
adapter and compile it with the dependency. Expose a target-specific
C ABI for the initial native backend. Keep panic handling inside the
adapter under Rust's [unwinding rules](https://doc.rust-lang.org/nomicon/ffi.html#ffi-and-unwinding).
This is a backend choice. The general trust rules do not depend on C.

## Checking and reporting

Apply the same contract checks in `alunan check`, build and run.
Report a missing target bridge even when a compatible Rust crate
exists on the build machine. Keep [core-only defaults](../0070-core-by-default.md).
A dependency requiring a runtime, allocator or OS service must satisfy
the selected environment. Never introduce those facilities implicitly.

Extend the [host report](../0071-host-environments.md#explaining-a-build)
with the source import, resolved dependency, operation, mode, bridge
identity, runtime requirements and review identity where applicable.
List build-time execution separately. If an executable admits ambient
foreign execution, state that its named host effects cannot enumerate
all possible process activity. A reviewer must follow the foreign
dependency to learn more.

Erase static evidence after checking. Generate no per-call review
lookup or runtime effect switch. Keep representation checks that
depend on runtime values and account for their failure paths.

## Checks for the prototype

1. Call both versions of the checksum on empty and nonempty slices.
   Compare results with a direct Rust call and check the input address
   for a nonempty slice. Verify the bridge performs no copy.
2. Remove each required effect from the unreviewed helper in turn.
   Reject each omission. Repeat through a generic callback and a
   locally installed handler.
3. Rename a dependency and preserve identity. Resolve two versions
   and reject substitution of one version's effect for the other.
4. Add logging without changing the Rust signature. Reject the stale
   review on clean and cached builds. Do not retry in foreign mode.
5. Admit only the checksum. Reject a reviewed import of its sibling,
   a copied admission record for a different build and an unsupported
   pointer signature in either mode.
6. Reject unreviewed execution in an environment requiring mediated
   access. Reject both modes when the target lacks the bridge.
7. Trigger a panic in an isolated test process. Observe termination
   without unwinding into Alunan. Reject a nonblocking promise on
   the unreviewed import.
8. Add a build script with an observable action. Under a policy that
   disallows build-time execution, reject before that action occurs.

## Prototype evidence

Run the [two checksum commands](../../../examples/rust-checksum/README.md).
Search for `use foreign` and `use reviewed` in the example, then follow
`checksums` in its manifest to the public re-export. The foreign
command propagates the dependency effect, Abort and Stall through a
helper. The [package tests](../../../tests/packages/rust.rs) rename
one instance across a package boundary and then switch the application
to a different version. Only the first application can call the helper
under its declared effect. A panic terminates the child process.

The [admission check](../../../src/adr_0091_cargo_integration/bridge/admission.rs)
matches the selected implementation before type checking a reviewed
call. It compiles the verified bytes in a private directory. Editing
the live source invalidates the next check even under `--locked`.
Neither a matching signature nor a review of a sibling admits an item.
The toolchain admits the [checksum](../../../examples/rust-checksum/README.md#what-the-review-covers)
and [two visitors](../0134-rust-visitors.md) under separate signatures.
A package cannot supply its own review.
