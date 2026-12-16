# 0075. Package chips, boards and drivers as ordinary libraries

Status: Proposed

Scope: [Library contracts](README.md#library-contracts)

The proposed chip and board packages exercise ordinary moves and
loans. The provider supplies resource identities and image layout.
See the [hardware review](reviews/hardware.md#adr-0075-board-ownership).

## Context

Can firmware use the header pin marked D2 while the display uses its
clock? Which file would a board author change if the next revision
routed that clock to another pad?

```sh
rg -n 'D2|displayClock|move p2|p2Clock|configureClock' docs/adr/007{4,5}-*.md
rg -n 'board =|^station =' docs/adr/0068-packages.md
```

On the illustrative Panel A board, D2 and the display clock share P2.
Follow the board constructor to the move of P2. Follow the route
declaration to the chip package. Check the board schematic for the
physical connection and the chip manual for the permitted function.
A reviewer needs both sources even when the program type-checks.

## Decision

Use [ordinary packages](0068-packages.md) and [modules](0067-modules.md)
for hardware support. Give each physical fact one defining package.
Keep the application's choice of how to use it in the
[executable root](0073-application-composition.md).

| Package | Owns | Depends on |
| --- | --- | --- |
| Chip | Resource types, canonical identities, supported routes and checked peripheral operations | Core and the specific provider interfaces it uses |
| Board | Physical connections, reserved resources, board revisions and assembly functions | The chip package and any onboard device drivers it uses |
| Portable driver | Device protocol, error handling and required transport contract | Core and explicit interfaces such as a transaction trait |
| Firmware | Choice of board, configuration, sharing policy and application handlers | Board, selected drivers and application library |
| Simulation | Local implementations and test fixtures | Application library and any portable drivers under test |

These are roles. A vendor can ship several board modules together when
they share dependencies and release together. Split packages when a
consumer would otherwise have to check an incompatible provider.
A driver for an external display must be usable without importing the
board that happened to be used during development.

### A package layout

```text
hardware/
    chips/chip-a/
        alunan.toml
        src/lib.alu
        src/pins.alu
        src/spi.alu
    boards/panel/
        alunan.toml
        src/lib.alu
        src/rev_a.alu
        src/rev_b.alu
    drivers/display/
        alunan.toml
        src/lib.alu
```

The board manifest uses an ordinary dependency edge.

```toml
[package]
name = "panel"
version = "0.1.0"

[dependencies]
chip = { package = "chip-a", path = "../../chips/chip-a" }
```

The firmware can name this package `board` and import
`use board::rev_a::assemble;`. Re-export chip types through the board
when callers need them in signatures. Preserve the chip declaration's
identity across re-exports. A second copy of the chip package in another
directory cannot supply interchangeable resource types.

The filenames above are conventions. No directory name selects a board,
runs an initializer or registers a provider. All packages start with
[core](0070-core-by-default.md). A fixed-storage driver can operate
without a heap, OS services or the rest of std.

### From chip resources to board roles

Use the hypothetical ChipA from [ADR 0074](0074-trusted-declarations.md).
Its startup provider supplies one owned `Parts<I>` for this example.
The fresh identity I belongs to the chip instance. Each field identifies
one available resource within that instance. The provider withholds
resources reserved by startup. The chip library supplies a checked
split when its representation is private.

The following sketch assumes public fields on Parts. Only the provider
can create the underlying pin and controller owners. A board can
rearrange those values without issuing new ones.

```text
// boards/panel/src/rev_a.alu
use chip::{ChipA, Parts, Pin, Spi, P2, SPI0};

pub type Remaining<I> = Parts<I> without { p2, spi0 };

pub struct Panel<I> {
    pub displayClock: Pin<ChipA, I, P2>,
    pub displayBus: Spi<ChipA, I, SPI0>,
    pub remaining: Remaining<I>,
}

pub fn assemble<I>(parts: Parts<I>) -> Panel<I> {
    let { p2, spi0, ..rest } = move parts;
    Panel {
        displayClock: move p2,
        displayBus: move spi0,
        remaining: move rest,
    }
}
```

The [explicit split](0021-typed-remainders.md) leaves no P2 in
`remaining`. Document D2 as another name for displayClock. Do not add a
second field. A driver choosing D2 as GPIO must consume or borrow that
same owner. A shared physical label adds no independent grant.

This example exposes every remaining resource supplied by the chip.
If the board reserves a pad for another purpose, split it out and keep
its owner private. Use an explicit `only` list for a fixed public set
so a new chip field cannot silently expand that set. Account for the
private remainder on every returning path.

The constructor has no effects because it only moves values. It cannot
establish that a display is attached. Public fields also let a caller
reassemble a Panel from compatible parts. If an operation depends on
verified board wiring, require the [admitted board fact](0074-trusted-declarations.md#what-admission-records)
or a board identity supplied by trusted startup. A field name alone
cannot certify the connection.

### Configuration and use

Keep physical assembly separate from fallible device configuration.
For a display wired to P2, the firmware follows this sequence.

1. Accept `Parts<I>` through a [declared startup slot](0072-program-entry-points.md).
   Move it into `rev_a::assemble`. If startup instead lends a configured
   board, borrow its fields directly. A loan cannot supply an owned split.
2. Split the panel into its clock pin, controller and remainder. Pass
   the pin by move, the controller by exclusive borrow and the chip's
   `p2Clock()` evidence to `configureClock`. Declare
   `DeviceConfigure<P2, I>` and `DeviceConfigure<SPI0, I>` as specified
   by the [route contract](0074-trusted-declarations.md#a-clock-route-on-an-illustrative-chip).
3. On success retain the configured pin alongside the controller.
   A complete transport constructor must account for the other required
   signals and device selection too. A clock route alone cannot perform
   a transaction. Lend the driver only the resulting device endpoint.
4. On failure retain the controller and remainder. Recover or release
   the pin according to the returned state. Never return an uncertain
   pin as a usable GPIO. On a returning path also account for every
   successfully acquired owner under the [cleanup rules](0014-explicit-cleanup.md).

Require the driver to declare the operations it performs. Its transport
implementation must propagate the actual effects to the application.
For two devices sharing one controller, give a single owner responsibility
for serializing complete transactions. Issue separate endpoints tied to
the selected devices. Reject overlapping exclusive loans. Never infer a
mutex, allocation or interrupt policy from the presence of two drivers.

### Selecting a revision and building an image

For fixed hardware, select the revision in source and check its required
facts against the selected provider. A changed connection belongs in
`rev_b.alu`. A newly required silicon route belongs in the chip package.
An unchanged display protocol requires no driver edit.

For revision detection at boot, use an explicit fallible operation.
Return a tagged choice of supported revisions and match it before
assembly. Move the one resource set through the chosen branch. Reject
unknown revisions before configuration. Erase evidence for fixed facts
under [ADR 0032](0032-compile-time-enforcement.md). Keep a runtime
choice only while the program needs it.

The [machine target](0069-compilation-targets.md) fixes the ABI.
The selected startup provider identifies the reset entry, available
memory regions, reserved ranges and completion behavior. Use the root's
resolved startup type to check compatibility. When that type identifies
only a chip, it cannot distinguish two boards with different memory maps.
Require an explicit board-specific startup binding in that case. Reject
ambiguity before linking. Never take a memory map from the first package
that supplies one. Include the selected revision, startup objects and
link layout in the artifact's build inputs.

### Adding hardware support

| Change | Required work |
| --- | --- |
| New driver using an existing transport | Publish checked library code. Exercise it with a scripted transport and a real device. |
| New board using existing resources | Publish the board assembly and dependency declarations. Reuse an existing startup binding where its guarantees suffice. |
| New trusted connection, memory layout or startup slot | Supply revision-specific evidence and obtain provider admission for the new claim. |
| New chip on a supported ABI | Supply resource identities, routes, implementation contracts and startup support. Review the new provider declarations. |
| New instruction set or ABI | Add target and backend support before enabling a hardware provider. |

A third party can distribute ordinary libraries independently. The
first trust model requires a toolchain provider update for new trusted
claims. A dependency version alone cannot authorize register access.
Use [portable hardware interfaces](0076-portable-hardware-interfaces.md)
for driver endpoints and [register operations](0077-register-access.md)
for memory-mapped devices. Bind [interrupt handlers](0078-interrupts-and-concurrency.md)
where the firmware owns the line. Leave DMA lifetimes for a separate
decision.

## Checks for the prototype

1. Assemble Panel A. Reject a second move of P2 and access through
   `remaining.p2`. Accept sequential borrows through two names for the
   same pad. Reject simultaneous exclusive borrows.
2. Change the board's clock pad without changing the route evidence.
   Diagnose the mismatch at configuration. Reject a controller from
   a second chip instance even when the model matches.
3. Inject a failed configuration after the pin changes mode. Require
   recovery before reuse. Check that the controller and every remaining
   owner are accounted for on the returning path.
4. Select a fixed revision and inspect the generated code for redundant
   revision tests. Supply an unknown revision at boot and observe zero
   configuration writes.
5. Give two boards on one ABI different reserved memory ranges. Reject
   an ambiguous startup binding. Link each selected image against its
   own layout and reject a section overlapping a reservation.
6. Build a scripted display test without the chip or board package in
   its dependency graph. Verify that it needs no hardware grant. A
   physical build must still resolve every required provider operation.
