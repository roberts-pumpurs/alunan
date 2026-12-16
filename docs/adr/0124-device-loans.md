# 0124. Lend the virtual sensor and lamp at startup

Status: Accepted for the prototype

Scope: [Platform requirements](README.md#platform-requirements)

## Question

Can a second handler issue a command after the first loses arbitration?

```sh
rg -n 'SensorPort|Reader|ArbitrationLost|Unavailable' examples/weather src/library/sensor.alu
rg -n 'fn device|only one|complete controller transaction' src/adr_0071_host_environments
```

Follow the two handler installations in [retry.alu](../../examples/weather/retry.alu).
Both borrow the same port. The [transaction](../../src/library/sensor.alu)
sets its private `lost` field before reporting arbitration loss. The
second handler sees that field before issuing any command. Previously
each call to `sensor()` created a fresh record with `lost` set to false
for the same controller.

## Decision

[Virtual Chip A](0086-virtual-board.md) starts with one configured
sensor at address 0x48 and one lamp. Startup lends each requested
device to the [firmware](../../examples/weather/firmware/src/main.alu)
for the duration of `main`.

```alu
fn main(port: &mut SensorPort, lamp: &mut Lamp) -> Int
    needs ProbeRead, ProbeWrite, LampWrite, EventsQuery, OverrunAck, LineConfigure
```

The launch checker matches the original declaration and its provider
source. A board can re-export the type under another name. A second
parameter of that type would request a second exclusive loan, so the
checker rejects it. A user declaration with the same fields cannot
select a launch slot. Other targets lack both slots. Ordinary loan
checks apply to calls and [handler captures](0063-stateful-handlers.md).

A loan identifies the device. Each operation still requires its
declared effect. The lamp accepts an exclusive loan on every write.
Only provider code can issue the two parts of a sensor transaction.
This keeps a caller from reading a stale sample or bypassing the
arbitration check. Use `I2cWriteRead.writeRead` for the whole exchange.

The sensor implementation lives with the type, so the usual rule
for implementing a foreign trait still applies. Moving it out of the
example makes the implementation harder to find through the board's
re-exports. Run `alunan explain --host -p firmware --target thumbv6m-none-eabi`
in `examples/weather` to see the file, calls and launch loans.
The [provider digest](../../src/adr_0074_trusted_declarations.rs)
covers that Alunan file and the register implementation.

## Evidence and limits

The [package tests](../../tests/packages.rs) exercise duplicate aliases,
overlapping loans, private fields, direct register calls and wrong
targets under check, build and run. The [emulator](../../examples/weather/verify.py)
injects loss at each of three arbitration checks. A successful retry
test requires both distinct errors in order and zero further bus accesses.

The linked weather image built with Zig 0.14.1 checks arbitration
three times and performs no identity comparison. Its stack bound
remains 212 bytes. This decision covers one fixed endpoint per device.
The event register and IRQ0 still use the scoped interrupt provider.
Multiple chip instances, configurable routes and physical board aliases
need separate evidence under [ADR 0075](0075-hardware-packages.md).
