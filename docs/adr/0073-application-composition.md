# 0073. Wire application resources in the executable root

Status: Proposed

Scope: [Library contracts](README.md#library-contracts)

The weather station illustrates how an application chooses handlers.
Its devices and handler names are provisional.
See the [hardware review](reviews/hardware.md#adr-0073-application-composition).

## Context

Can the weather station simulator turn on a physical indicator?
Which input determines whether the firmware writes to it?

```sh
rg -n 'fn main|fn sample|with (ProbeInput|LampOutput|FixedInput|RecordOutput)|Device(Read|Write)' docs/adr/0073-application-composition.md
rg -n '^board =|^station =' docs/adr/0068-packages.md
```

Start at each binary's `main`. Follow the installed handlers to their
captured values and the calls in `sample` to see their order. The
simulator records a value in a local variable. The firmware borrows
two devices. To find the physical pins, follow the board package and
the startup provider that issued those devices.

## Decision

Use ordinary Alunan calls, ownership and handlers to compose a program.
The [executable root](0072-program-entry-points.md) chooses the concrete
resources and implementations. It can delegate setup to ordinary
functions with explicit inputs, results and effects. The compiler
checks that composition. It never searches the dependency graph for a
driver or chooses between two matching devices.

Keep the choices in the following places.

| Decision | Owner | Where to look |
| --- | --- | --- |
| Which libraries can this executable import? | Package author | [Manifest dependencies](0068-packages.md) |
| Which resources exist and how are they connected? | Chip and board packages | Resource types and board constructors |
| Who can supply the initial values? | [Host environment](0071-host-environments.md) | Trusted launch interface and grants |
| Which devices, drivers and handlers does this run use? | Executable | Parameters of main, constructor calls and handler installations |
| Which operations does the algorithm require? | Portable library | Function parameters, traits and `needs` clauses |

No additional wiring file, registration step or language keyword is
required. A simple executable can call one function directly. Use a
helper when several roots share a sequence of setup calls.

### Choose a value or a service

Follow [ADR 0006](0006-traits-and-effects.md). Pass a value when the
caller needs to select a particular object. Use a trait when several
types support the same operations on that value. Use a handled effect
when a caller wants to supply a service throughout a chain of calls.

For example, pass both probes explicitly to a driver that compares
two readings. Installing two handlers for the same effect would make
the nearest one serve both requests. A station that needs one reading
per cycle can use a single input service. The handler borrows the
selected probe. Only the executable needs to know which one it chose.

### A portable station

Use the [weather workspace](0068-packages.md#a-workspace-with-distinct-environments).
These sketches use proposed syntax for a one-cycle program. The
sample byte is a sensor code. A value of 30 or more turns on the lamp.
A failed read leaves the lamp alone.

```text
// station/src/lib.alu
pub enum Fault { Read, Write }

pub effect Input {
    fn read() -> Result<u8, Fault>;
}

pub effect Indicator {
    fn set(on: Bool) -> Result<Unit, Fault>;
}

pub fn sample() -> Result<Unit, Fault> needs Input, Indicator {
    let code = Input.read()?;
    Indicator.set(code >= 30u8)
}
```

This library uses [core alone](0070-core-by-default.md). Its operations
depend on neither a board type nor a system allocator. Both callers
use the same function and the same effect declarations.

### Firmware selects the devices

Assume a board package exposes a configured sensor and lamp through a
borrowed `Pico<G, H>`. Its startup interface grants each device its own
identity. For this example the probe driver's `readCode` returns a byte
or a device error. The lamp driver's `set` returns Unit or a device
error. The board explicitly supports returning a status after one cycle.

```text
// firmware/src/main.alu
use board::{Pico, Probe, Lamp, Sensor, StatusLight};
use station::{sample, Fault, Input, Indicator};
use std::hal::{DeviceRead, DeviceWrite};

handler ProbeInput<G>(probe: &mut Probe<G>) implements Input {
    fn read() -> Result<u8, Fault> needs DeviceRead<Sensor, G> {
        match probe.readCode() {
            Ok(code) => Ok(code),
            Err(_) => Err(Fault.Read),
        }
    }
}

handler LampOutput<H>(lamp: &mut Lamp<H>) implements Indicator {
    fn set(on: Bool) -> Result<Unit, Fault> needs DeviceWrite<StatusLight, H> {
        match lamp.set(on) {
            Ok(()) => Ok(()),
            Err(_) => Err(Fault.Write),
        }
    }
}

fn main<G, H>(board: &mut Pico<G, H>) -> Int
    needs DeviceRead<Sensor, G>, DeviceWrite<StatusLight, H> {
    let result = handle (handle sample() with ProbeInput(&mut board.probe))
        with LampOutput(&mut board.lamp);
    match move result {
        Ok(()) => 0,
        Err(_) => 1,
    }
}
```

The board types, HAL import and generic handler syntax are illustrative.
The example assumes two independent devices and reviewed bindings for
[DeviceRead and DeviceWrite](../host/registry.md). It makes no claim
about peripherals fitted to a stock Pico. A board without a completion
action needs a nonreturning root that drives the same cycle.

Trace the effect check from the inside out.

| Expression | Remaining requirements |
| --- | --- |
| `sample()` | Input, Indicator |
| Install ProbeInput | `DeviceRead<Sensor, G>`, Indicator |
| Install LampOutput | `DeviceRead<Sensor, G>`, `DeviceWrite<StatusLight, H>` |

The write effect remains required even when a particular read fails.
If the probe driver also writes a register selector before reading,
include its write permission on the sensor grant. The lamp's write
permission cannot cover that operation. Propagate extra effects through
the handler and root. Reject an unavailable binding during checking.

### Simulation selects local state

The simulation package depends only on station. Its input always
returns 30. Its output records the requested state in caller storage.

```text
// simulation/src/main.alu
use station::{sample, Fault, Input, Indicator};

handler FixedInput implements Input {
    fn read() -> Result<u8, Fault> {
        Ok(30u8)
    }
}

handler RecordOutput(state: &mut [u8]) implements Indicator {
    fn set(on: Bool) -> Result<Unit, Fault> {
        if state.len() == 0 {
            return Err(Fault.Write);
        }
        if on {
            state[0] = 1u8;
        } else {
            state[0] = 0u8;
        }
        Ok(())
    }
}

fn main() -> Int {
    let mut state = [2u8; 1];
    let result = handle (handle sample() with FixedInput)
        with RecordOutput(&mut state);
    match move result {
        Ok(()) => {
            if state[0] == 1u8 { return 0; }
            1
        },
        Err(_) => 1,
    }
}
```

The single byte starts at 2. That value distinguishes no write from a request to turn the
lamp off. The [capture loan](0063-stateful-handlers.md) ends before the
match reads state. Both services are handled locally. The simulator
requires no device binding, allocator or OS service. It exercises the
threshold and error paths when supplied with the corresponding fixtures.
It cannot verify physical wiring or timing.

### Resource ownership and startup failure

In the firmware example the launcher owns the board. The two handlers
borrow [disjoint fields](0023-mixed-field-borrows.md). The outer handler
holds its loan through evaluation of the inner expression. Reject an
overlap even when the algorithm makes sequential requests. When two
drivers share a bus, lend the bus sequentially or pass capabilities from
a provider that explicitly arbitrates transactions. Never infer a lock,
duplicate a controller or silently change the lifetime of a borrow.

If startup transfers ownership, use an [explicit split](0021-typed-remainders.md)
such as `let { probe, lamp, ..rest } = move board;`. The root must account
for the remainder too. Lend each helper only the resources it needs.
Passing a whole board makes every accessible field available to the
callee and obscures which resources the helper depends on.

Run constructors in source order. A fallible constructor that consumes
resources must specify which owners it returns on failure and which it
releases itself. If configuring the lamp fails after the probe succeeds,
the root still owns the probe. Schedule [defer](0052-defer.md) immediately
for infallible releases. For fallible releases, end handler loans, run
cleanup in reverse acquisition order and use [finish](0018-finish.md)
to retain work and cleanup errors before mapping the result to a status.
A failed write gives no reason to repeat a completed read or assume the
physical output is unchanged.

### Review and diagnostics

Search for `with ProbeInput` to find applications using that adapter.
A helper can hide the actual installation one call away from main.
Follow its arguments and declared effects. Requiring every installation
to appear literally in main would force shared setup into every binary.

Extend [the host explanation](0071-host-environments.md#explaining-a-build)
with the source chain from request to provider. For the firmware read,
show `sample -> Input.read -> ProbeInput.read -> board.probe.readCode`,
the sensor grant G and the selected binding. For simulation, stop at
FixedInput. Keep the chain available for a missing-effect diagnostic.
No runtime registry or dynamic dispatch table is required by this rule.

## Prototype evidence

The [simulation](../../examples/weather/simulation/src/main.alu)
lends a script and a lamp to [stateful handlers](0063-stateful-handlers.md#borrowing-a-record).
The script counts I2C attempts. The lamp records the requested value
before reporting success or failure. After both loans end, the caller
checks the exact fault, both counts and the requested value. A failed
read leaves the initial value 2 and zero write attempts.

The [firmware](../../examples/weather/firmware/src/main.alu) uses
the [virtual board](0086-virtual-board.md). The chip provides one
fixed endpoint per service. The prototype still lacks a board owner
that can split into independently configured, fallible devices.

Run `cargo test --locked -- station_simulation firmware_requires_each record_state_excludes`
for the handler, effect and loan checks. The [emulator](../../examples/weather/verify.py)
also checks every register access on the error paths.

## Checks for the prototype

1. Supply 29 and 30 to the same station function in separate runs.
   Expect one read and one write each, with recorded states 0 and 1.
   Inject a read failure. Expect Fault.Read and state 2.
2. Fail the lamp write. Expect Fault.Write, one read and one attempted
   write. End both loans before inspecting the recorded calls.
3. Remove the lamp effect from firmware. Diagnose the installation and
   show the operation that requires it. Add a sensor write and verify
   that the lamp grant cannot satisfy it.
4. Capture one controller exclusively in both handlers. Reject the
   second loan. Accept independent fields and sequential nonoverlapping
   borrows. Reject a second move of the same controller.
5. Fail the second constructor and the first owner's release. Preserve
   both failures. Check exactly one release and zero calls to sample.
6. Build simulation without the board package in its dependency graph.
   Expect no hardware imports or host requests. Check firmware without
   its provider and report the missing binding before launch.
