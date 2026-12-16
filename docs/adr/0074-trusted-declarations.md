# 0074. Admit specific host declarations and hardware facts

Status: Proposed

Scope: [Platform requirements](README.md#platform-requirements)

The toolchain checks declaration identity and applicability. Provider
review establishes physical facts such as pin routing.
See the [hardware review](reviews/hardware.md#adr-0074-trusted-declarations).

## Context

Can a driver make pin P2 a clock output for controller SPI0 by
implementing a trait? If the route is valid, can two drivers use the
same pin at once?

```sh
rg -n 'p2Clock|ClockRoute|configureClock|DeviceConfigure' docs/adr/0074-trusted-declarations.md
rg -n 'DeviceConfigure|DeviceWrite' docs/host/registry.md
```

Follow `p2Clock` to the chip provider's evidence for that route. Follow
the pin and controller arguments to their [startup owner](0072-program-entry-points.md).
Then check the caller's effects. These searches answer different questions.
The route says what the chip supports. The owners establish who can use
the devices. The effect says whether this function may configure them.

A reviewer still needs the chip reference manual to verify the route
and the board schematic to verify the external connection. The compiler
can check consistent use of a false hardware description. It cannot
discover the mistake from the program.

## Decision

Admit a specific declaration for a specific contract and target.
Keep the admission list in the selected toolchain's versioned provider
descriptions, alongside the binding descriptions from
[ADR 0071](0071-host-environments.md). Check ordinary Alunan bodies in
every package, including packages that supply admitted declarations.
No package, module, trait implementation or source annotation can give
itself authority.

| Declaration | Who establishes it | What the compiler can rely on |
| --- | --- | --- |
| Host operation | A reviewed provider binding for a [registered contract](../host/registry.md) | The named operation obeys its signature, effects, failure and ownership rules. |
| Initial resource | A reviewed launcher or startup slot | One invocation supplies the declared resource under the stated passing mode and scope. |
| Derived resource | A checked construction from existing values or a reviewed acquisition operation | The result preserves the required provenance and the input ownership rules. |
| Hardware identity | The selected chip description and startup provider | A canonical resource name denotes one physical resource within a particular instance. |
| Hardware fact | A reviewed chip or board declaration with a source reference | The exact relation holds for the stated model, package and revisions. |

Keep the [registry](../host/registry.md) authoritative for effect names
and grant forms. Provider descriptions map those names to implementations.
A hardware fact adds no effect or grant. A new host operation must enter
the registry before a provider can implement it.

### What admission records

Each record must identify the declaration without relying on import
spelling. Record the following in reviewable text.

* Give the resolved package source, version, library root, module path,
  item and declaration kind. Include the reviewed content identity of
  the implementation and any generated data, native objects or support
  code on which the claim depends.
* Identify the applicable target ABI and provider revision. Add the chip
  model, package, silicon revision or board revision wherever they change
  the claim. A CPU target alone cannot select a pin map.
* For an operation, reference the registry entry and contract revision.
  Match its full signature, scope relationships, effects, ownership
  transfers, error outcomes and implementation entry. For a launch slot
  record its type, passing mode, source of authority and alias constraints.
* For a hardware fact, give the exact relation and its evidence. Cite the
  document revision, table or schematic location and applicable errata.
  For generated facts also identify the input and generator revision.
  Review the resulting declarations. Generation alone certifies nothing.

Keep the records with the provider sources and distribute the reviewed
set with the toolchain. Resolve them against the exact inputs used for
the build. An [alunan.lock entry](0068-packages.md#dependency-resolution-and-identity)
selects dependencies but permits local edits. It cannot attest to the
reviewed contents of a provider. A changed implementation with the same
package name, version and path needs fresh admission.

The first implementation accepts only records distributed with the
toolchain. A third party can publish a checked driver or board wrapper
that composes existing capabilities without special approval. A new
trusted operation or physical fact needs review and inclusion in the
toolchain's provider set. This costs a distribution update. It keeps
trust decisions independent of the application dependency graph.
The on-disk encoding and any independent provider distribution channel
remain open.

For example, the [counted stdout write](../host/contracts.md#operation-list)
has a Stdout service contract. The [Darwin provider](../host/darwin.md#first-milestone-bindings)
binds it to a write on the granted stream. The library function
`Stdout.line` calls that operation for the payload and newline. It needs
no separate admission. A new implementation of the counted write
requires review even if the public signature stays the same.

### What ordinary code can construct

A module can declare a new type, implement a trait, describe a policy
and construct its own values. For example, an application can define
a simulated pin and implement the same driver trait as a physical pin.
It can also wrap a real pin it receives and expose fewer operations.

An admitted resource has an opaque origin. Only the designated startup
slot or acquisition operation can produce an initial value of that
origin. Ordinary code can receive, move, borrow, split and return such
values under the [ownership rules](0013-moves-and-copies.md). It cannot
fabricate one with a literal, a zero-sized layout, a cast, a byte copy
or an implementation of Copy. Checking this rule also applies inside
the provider package. Module privacy alone would leave every descendant
of the defining module able to construct a private representation.

Aliases and re-exports preserve the original declaration identity.
A second package with identical source names has its own identities.
A new policy type cannot relabel a grant, and binding a new
[grant identity](0031-grant-identity.md) cannot duplicate a resource.
An acquisition such as a file open still checks current host authority.

### A clock route on an illustrative chip

Suppose the chip manual lists P2 as a clock output for SPI0. The
provider exposes a typed fact. These signatures sketch the interface
seen by checked code. They introduce no syntax for declaring an
unchecked function in an application.

```text
fn p2Clock() -> ClockRoute<ChipA, P2, SPI0>

fn configureClock<I, P, C>(
    pin: Pin<ChipA, I, P>,
    controller: &mut Spi<ChipA, I, C>,
    route: ClockRoute<ChipA, P, C>
) -> Result<ClockPin<ChipA, I, P, C>, ConfigureFailure<ChipA, I, P>>
    needs DeviceConfigure<P, I>, DeviceConfigure<C, I>
```

Here `I` identifies the startup binding of one chip resource set.
Both fields come from that binding. `P` and `C` identify distinct
resources within it. The example uses one grant for the aggregate.
Independently issued grants cannot be assigned the same identity by
a caller. A board with two instances of ChipA can reuse the same
model-level fact but cannot combine a pin from one with a controller
from the other.

```text
let configured = configureClock(move p2, &mut spi0, p2Clock());
```

The example assumes that configuration changes both resources. It
requires both grants. The provider can supply the static fact repeatedly.
Obtaining that fact leaves P2 available. Moving `p2` consumes the single available
pin owner. Success returns that owner in clock mode. The controller
loan ends on return. A later transfer that depends on the route must
also borrow the configured pin or an aggregate that owns it.

On failure the provider must describe the remaining state of both
resources. For this signature, require the controller to remain usable
under its original contract. The failure value must return the original
pin when unchanged or a restricted owner requiring recovery when the
mode is uncertain. Reject this binding shape for hardware that can also
leave the controller in an unknown state. Such a transition must take
both owners and account for both outcomes.

A trait such as `SpiClock<SPI0>` can help a driver select an implementation.
[Coherence](0067-modules.md#visibility-and-identity) cannot verify the
claim on a local wrapper. The checked driver must still supply the exact
route evidence to the trusted configuration operation. A fake trait
implementation cannot create that evidence. Neither a valid route nor
a configured pin proves that a sensor is attached.

### Physical identity and changing facts

Identify a resource by its instance and canonical physical identity.
If two board labels name the same pad, route both labels to the same
owner. Reject an initial layout promising independent exclusive owners
for both. Alternate pin functions compete for the same owner. A
[board constructor](0075-hardware-packages.md#from-chip-resources-to-board-roles)
can move it into one role or lend it sequentially. Sharing requires a
provider with an explicit arbitration contract.

Erase evidence for a fixed route under [ADR 0032](0032-compile-time-enforcement.md).
No runtime table lookup, identity tag or comparison is needed for the
example. The actual register writes still occur. If the route depends
on a revision discovered at boot, validate that revision explicitly
before issuing revision-specific evidence. An unknown revision cannot
use a more permissive default. Represent mutable state such as the
current pin mode in the owner or revalidate it at the operation when
the host cannot exclude external changes.

### Checking and review

Resolve admission after package and target selection and before checking
uses of trusted operations. Reject a missing, conflicting, stale or
inapplicable record. Show the requested declaration, its source,
the selected provider and the mismatch. Never resolve a conflict by
dependency order. Apply the same decision to check, build, run and
interpretation. Include the selected records and reviewed content
identities in [cache inputs](0038-cache-lifetime.md).

Extend [the host report](0071-host-environments.md#explaining-a-build)
with the source of each trusted claim used by the program. For the
example show the configuration call, the chip binding, the owner of P2,
the exact route declaration and its evidence reference. Distinguish
compile-time facts from operations that contribute code to the image.
Reviewing a report requires one additional lookup into the provider
description. It gives the reviewer the precise external claim to check.

## Checks for the prototype

1. Re-export a valid route through a board package. Accept it. Copy
   the declaration into an application and reject the substitute. Repeat
   with a local wrapper implementing the expected trait.
2. Keep the route but substitute P3, another controller or a different
   chip instance in separate calls. Reject each before configuration.
   Remove either configuration effect and reject the call independently.
3. Give two board labels the same pad identity. Reject independent
   exclusive startup slots. Accept two sequential borrows of one owner.
4. Force a partial transition. Reject normal use of an uncertain pin
   before recovery. Reject reuse of the moved input on either outcome.
5. Change reviewed provider code without changing its manifest or
   lockfile. Require the same stale-admission diagnostic with warm
   and empty caches. Restore the code and select a different revision
   outside the record's applicability.
6. Build a simulated driver using ordinary values. Require no physical
   grant or route record. Inspect the physical build for the required
   configuration writes and the absence of a runtime route check when
   the chip revision is fixed.

## Prototype evidence

How does the WebSocket server decide how many workers to start?

```sh
rg -n 'Threads.count|Threads_count|run_parallel' src/adr_0071_host_environments
cd examples/websocket
../../target/debug/alunan explain --host --locked --bin server
```

Follow `main` to [parallel.alu](../../src/adr_0071_host_environments/parallel.alu).
That body checks the callback's type and calls `Threads.count`. The
compiler replaces the body with a call to `run_parallel`. Follow the
[operation record](../../src/adr_0071_host_environments/bindings.rs)
to [native.c](../../src/adr_0071_host_environments/native.c) for the
actual loop. Darwin counts online CPUs with `sysconf`. Linux counts
the CPUs in the calling thread's affinity mask. The
[launcher](../../src/adr_0071_host_environments/launch.c) requires
`ALUNAN_THREADS=all` before it calls the application.

The compiler identifies an operation by its toolchain declaration
or built-in instruction. A local handler for a user-defined
`Threads.count` selects no host binding. Each target has at most one
entry for a given service and method. The [admission check](../../src/adr_0074_trusted_declarations.rs)
hashes the operation table followed by the sources for the selected
provider. Each input contributes its BLAKE3 digest. The provider
manifest names the target ABIs, schema 2, revision 1 and the expected
digest. Changing the shared table requires reviewing all three manifests.
The [registry](../host/registry.md) lists the available grant forms.
The compiler tests check that each binding names a service or scoped
grant and that the provider digest covers its adapter.

To repeat the stale-provider check, build a second compiler in a
scratch copy. Change the Darwin CPU description in `bindings.rs` and
leave `provider.toml` unchanged. Run `check`, `build` and `run` on
the server with an empty cache and then with a cache populated by the
original compiler. All six runs produced the same diagnostic with the
manifest path, expected digest and a request site. Admission precedes
proof lookup. The empty cache stayed empty and the 40 existing proof
files kept their contents.

This implementation covers bundled operations and the fixed
[virtual Chip A devices](0124-device-loans.md). It does not admit
external provider packages or establish physical pin routes.
