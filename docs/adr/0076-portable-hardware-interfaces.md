# 0076. Give portable drivers typed device endpoints

Status: Proposed

Scope: [Library contracts](README.md#library-contracts)

The HAL names and signatures are provisional. The example uses the
proposed [trait method effect rules](0079-trait-method-effects.md).
See the [hardware review](reviews/hardware.md#adr-0076-portable-drivers).

## Context

Can a sensor driver change the address on a shared I²C bus? Does testing
the same driver on a laptop require a hardware grant?

```sh
rg -n 'readCode|I2cWriteRead|SensorPort|ScriptPort' docs/adr/0076-*.md
rg -n 'endpoint|controller' docs/adr/0075-*.md
rg -n 'DeviceRead|DeviceWrite' docs/host/registry.md
```

Follow the argument of `readCode` back to its constructor. The firmware
binds one address when it constructs `SensorPort`. The test passes a
`ScriptPort` backed by local bytes. A search for `DeviceRead` alone misses
the generic driver. Follow its trait bound to the selected implementation
to find the concrete effects. Inspect the provider and a bus trace to
verify what it actually puts on the wire.

## Decision

Ship portable hardware interfaces as ordinary [traits](0006-traits-and-effects.md)
under an explicit [`std::hal` import](0070-core-by-default.md). Keep
the contracts usable with core types and caller storage. Importing one
does not select a board, allocator, scheduler, console or host provider.
A package may publish another interface under its own name.

The [board or application](0075-hardware-packages.md) configures the
hardware and lends the driver an endpoint. Its type determines the
available operations. Its constructor binds the resource, configuration
and selection policy. A sensor gets no address argument, bus reset
operation or route back to the controller. A bus scanner needs a
different interface and an explicitly supplied bus owner.

### One driver, two implementations

This example uses provisional syntax for an effect parameter on a trait.
The sensor's identification register is at offset 1.

```text
// std::hal::i2c
pub trait I2cWriteRead<E> {
    fn writeRead(&mut self, command: Bytes, into: &mut [u8])
        -> Result<Unit, BusError> needs E
}

// drivers/sensor/src/lib.alu
use std::hal::i2c::{BusError, I2cWriteRead};

pub fn readCode<E, D: I2cWriteRead<E>>(device: &mut D)
    -> Result<u8, BusError> needs E {
    let mut reply = [0u8; 1];
    device.writeRead(b"\\x01", &mut reply)?;
    Ok(reply[0])
}
```

Under [ADR 0079](0079-trait-method-effects.md), the receiver determines
`E`. The two bounds below describe the implementations selected by
`readCode`.

```text
ScriptPort implements I2cWriteRead<{}>
SensorPort<I> implements I2cWriteRead<{DeviceWrite<I2C0, I>, DeviceRead<I2C0, I>}>
```

| Receiver supplied to `readCode` | Declared `E` for `I2cWriteRead` | Observable behavior |
| --- | --- | --- |
| `ScriptPort` | Empty | Check the next command against the script, copy the reply and advance a local cursor. Return an error on mismatch or exhaustion. |
| `SensorPort<I>` | `DeviceWrite<I2C0, I>, DeviceRead<I2C0, I>` | A bounded provider transaction writes the offset and reads one byte at the bound address on I2C0. |

Here `I` identifies the [grant](0031-grant-identity.md). The physical
example assumes a controller that performs both phases without separate
configuration, timing or polling requests. An adapter that reconfigures
the bus, drives a select pin or polls without a bound must include the
corresponding effects, including [`Stall`](0045-termination.md) where
required. Each helper propagates the union of the operations it uses
after accounting for explicit handlers. A read-only driver can require
a read trait alone. A combined transaction has its own contract because
two separate calls could release the bus between phases.

Keep [resource restrictions](0066-resource-restrictions.md) on the
capability. A fixed endpoint limits what its borrower can request
through that value. A controller-wide grant still covers the controller.
To enforce an address limit on the holder of a grant, require a
provider that enforces that restriction and exclude wider access.
An ordinary trait implementation supplies no [trusted evidence](0074-trusted-declarations.md)
of wiring, identity or authority.

### Synchronous contracts

All operations below borrow the endpoint exclusively for the call.
They return a result and release all buffer loans on every return path.
An implementation must finish or stop any access to caller storage
before returning, even on failure. Reject a binding that cannot meet
this condition. A transfer that outlives the call needs a separate
ownership contract.

| Module and trait | Operation | Success guarantee |
| --- | --- | --- |
| `gpio::InputPin` | `sample()` | Return the sampled electrical level. |
| `gpio::OutputPin` | `set(level)` | Set the output latch. External circuitry can still hold the line low. |
| `gpio::OutputState` | `latched()` | Return the commanded level. A driver that needs the line voltage must request sampling separately. |
| `i2c::I2cRead`, `i2c::I2cWrite` | `read(into)`, `write(bytes)` | Complete one addressed transfer ending in STOP. |
| `i2c::I2cWriteRead` | `writeRead(command, into)` | Send START, address for write, command, repeated START, address for read, reply and STOP. |
| `spi::SpiWrite` | `write(bytes)` | Select once, clock all bytes, wait for the last bit and deselect. Discard incoming bytes. |
| `spi::SpiExchange` | `exchange(out, into)` | Under one selection, clock one incoming byte per outgoing byte. Require equal lengths. |
| `spi::SpiTransaction` | `transaction(segments, into)` | Select once for the ordered segments. Pack only the exchange replies into caller storage. |
| `serial::Receive`, `serial::Transmit` | `receive(into)`, `send(bytes)` | Return the positive length of the received or accepted prefix for a nonempty buffer. A UART can still be transmitting accepted bytes. |
| `serial::Drain` | `drain()` | Wait until the last accepted frame has left the transmitter. |
| `adc::Sample` | `sample()` | Return one raw conversion from the configured channel. The endpoint specifies resolution and signedness. |
| `pwm::Duty` | `setDuty(ticks)` | Accept a setting from zero through the configured period inclusive, applied by the next cycle. Preserve the period. |
| `time::Delay` | `delayNs(duration)` | Wait at least the requested interval. Zero succeeds immediately. |

Require the endpoint to expose its fixed configuration to the
constructor that checks driver requirements. For example, validate SPI
mode, bit order and maximum clock rate before lending the device.
Use type evidence for fixed facts. Check a negotiated rate once and
keep the validated endpoint exclusive until reconfiguration consumes
it. Reject an unsupported mode or unrepresentable delay before starting.
A device that cannot produce constant low and high at the duty limits
cannot implement the full duty contract without an adapter.

Bind the I²C address and its width at construction. Reject empty I²C
phases, empty SPI transactions, empty SPI segments and unequal exchange
lengths before touching the bus. Validate the entire segment list first.
For serial operations an empty buffer returns zero immediately. A
nonempty receive waits for data or returns an error. Give polling a
separate operation with an explicit pending result. Silence on a UART
does not imply end of stream.

### Sharing and failure

One owner arbitrates each shared controller. A simple owner lends one
endpoint at a time. An adapter that permits multiple live endpoints
must serialize the entire transaction, including mode changes, selection,
completion and cleanup. Document how it handles contention and include
any waiting effects. Never interleave another device between an I²C
command and reply or between SPI segments. This guarantee covers local
clients of the owner. Another I²C controller can still win arbitration.

Use a common `BusError` with a failure kind, phase, known completed
prefix or `Unknown`, and an optional cleanup fault. Distinguish invalid
input, busy, address rejection, data rejection, lost arbitration,
timeout and other device faults. Identify the segment or phase to
which a byte count belongs. Only a reported received prefix is valid
reply data. An unknown count leaves the entire affected reply unusable.
Serial errors likewise report any known progress. Never replay a
failed command automatically. A device may already have acted on it.

On SPI failure attempt safe completion and deselection. On I²C failure
follow the controller's recovery rules. In particular, after losing
arbitration do not issue STOP on another controller's transfer. Preserve
both the original fault and any cleanup failure. If idle state cannot
be established, mark the shared owner unavailable before releasing
the loan. Every endpoint then fails before bus access until the owner
explicitly recovers or replaces the controller. Keep this runtime state
only where failure can leave the bus uncertain.

### Precedent and tradeoffs

Rust's embedded-hal 1.0 documents [I²C transaction boundaries](https://docs.rs/embedded-hal/1.0.0/embedded_hal/i2c/trait.I2c.html),
[device selection and flushing](https://docs.rs/embedded-hal/1.0.0/embedded_hal/spi/trait.SpiDevice.html)
and the [difference between latch and line](https://docs.rs/embedded-hal/1.0.0/embedded_hal/digital/trait.OutputPin.html).
Its companion embedded-io separates [reads](https://docs.rs/embedded-io/0.6.1/embedded_io/trait.Read.html)
from [writes and flushing](https://docs.rs/embedded-io/0.6.1/embedded_io/trait.Write.html).
Alunan binds the I²C address before handing the device to a driver and
tracks effects per operation. This costs more trait bounds for drivers
that use several operations. It keeps a one-operation driver usable
with a smaller adapter and makes its requirements visible in source.

## Checks for the prototype

Apply the same rules in `alunan check`, build and run.

1. Run `readCode` against a script expecting byte 1 and returning 42.
   Require 42, one consumed step and no host imports. Reject a script
   that silently calls a hardware provider under an empty effect set.
2. Instantiate with `SensorPort<I>`. Omit `DeviceWrite` and diagnose
   the path from `readCode` through `writeRead` to I2C0. Reject a second
   implementation selected only by a different effect set.
3. On a bus trace verify a repeated START with no intervening STOP.
   Inject arbitration loss and check that the adapter emits no STOP.
4. Submit a bad final SPI segment and observe no selection. Fail a
   valid transfer and its deselection. Check both errors, then try
   a second endpoint and observe no traffic until recovery.
5. Hold a commanded high pin low externally. Check that sampling and
   latch inspection disagree. Accept a short UART send and verify
   that drain waits for the final frame.
6. Inspect a fixed, exclusively owned instantiation for effect tags,
   runtime trait lookup, allocation and implicit locks. Require none.

## I²C evidence

Which part of the transfer can the caller trust after arbitration loss?
Search for `ArbitrationLost` in [the endpoint](../../src/library/sensor.alu)
and follow the [three controller checks](0086-virtual-board.md#sensor-endpoint).
The [error](0160-enum-causes.md) identifies the interrupted phase.
Each checked phase sends one byte. Loss confirms zero bytes in that
phase and leaves the reply buffer untouched. A loss at the read
address means the command already went out. The driver never resends it.

The [retry example](../../examples/weather/retry.alu) checks the
unavailable state through another handler. This endpoint has no
multi-byte phase, partial reply or recovery command.

### Multi-byte transfers

Can a second endpoint use the bus after the controller receives
two of three reply bytes and fails to issue STOP?

```sh
rg -n 'I2cController|fn (read|write|writeRead|complete)' src/library/i2c.alu
rg -n 'fn (failure|success|start|recover)|ShortAndStop' tests/library/i2c.alu
```

The [helpers](../../src/library/i2c.alu) check the requested lengths
and controller availability before the first START. Each call to
`startWrite` or `startRead` sends START and the bound address.
The helper calls `stop` in `complete`. On a combined
call the read starts only after the entire command succeeds. The
exclusive loan covers both phases and cleanup.

A [transfer error](0165-nested-enum-fields.md) counts confirmed bytes
in the named phase. Address rejection confirms zero. Data rejection
counts accepted command bytes. A count of two in the reply phase
makes only its first two bytes usable. Unknown progress leaves the
affected reply unusable. Follow the controller implementation to
check its count and the actual address on the wire.

After arbitration loss the controller retires without STOP. A
different controller may own the bus. Other transfer failures still
require an attempt to stop. If that fails, `TransferAndStop` preserves
the transfer error. A failed STOP after successful work returns
`Stop`. Both failures retire the controller. No path replays a command.

The [simulation](../../tests/library/i2c.alu) records one START,
one repeated START and one STOP for a successful combined call.
Two independent calls issue two STOPs. After loss or failed STOP,
a new binding and a read both fail without traffic. Recovery permits
a read from the second device. This controller models one active
endpoint at a time. It cannot verify the electrical signals.

## SPI evidence

After a timeout on the display, which bytes can the caller read?
Can the memory device use the same controller?

```sh
rg -n 'fn (command|failedRelease|bind|recover)|TransferAndDeselect' tests/library/spi.alu
rg -n 'fn (validate|selected|release|transact)|retire' src/library/spi.alu
```

The [driver](../../tests/library/spi.alu) asks for `SpiTransaction<E>`.
It writes `ab`, exchanges `cd`, writes `e` and exchanges `f`. The
[segment list](0164-record-slices.md) borrows the outgoing bytes.
The three reply slots belong to the exchanges in order. A caller
must follow the list to find each offset. One packed buffer keeps
mutable views out of the descriptors.

[transact](../../src/library/spi.alu) checks the entire list before
selection. Empty lists, empty segments, total length overflow and a
reply buffer of the wrong size fail without bus traffic. One exclusive
borrow covers selection through deselection. The controller checks
availability in `ready`. The driver cannot select a chip through its
transaction bound.

A controller reports known progress within the failing segment.
`WorkError.Timeout` and `WorkError.Device` count all confirmed bytes
clocked since selection, including writes. A timeout after three
bytes in this example leaves one valid reply byte, `c`. With unknown
progress the error names the zero-based segment. Discard its entire
reply and any later slots. The library never retries.

After any selection attempt the library drains and then deselects,
even if selection or transfer failed. `FinishError.Both` preserves
the work and cleanup failures. A failed drain, failed deselection
or impossible progress count calls `retire`. Follow the controller
implementation to check that retirement covers every device.

The simulation lends one device at a time. It checks mode, bit order
and clock limits when switching devices. After a timeout and a failed
deselection, the controller refuses a switch to memory and a second
write. Explicit recovery permits a memory exchange. Both WASI profiles
and the [virtual ARM program](../../tests/library/board-hal.alu) run
the simulation. It measures no electrical timing and supplies no
lock for concurrent owners.

## GPIO evidence

Does switching the lamp on prove that the line is high?

```sh
rg -n 'setIndicator|impl (OutputPin|InputPin|OutputState)|heldLow' examples/weather src/library -g '*.alu'
```

Both weather programs call [setIndicator](../../examples/weather/station/src/lib.alu).
Its [OutputPin](../../src/library/gpio.alu) bound lets it command the
latch. Follow the receiver to find out what else the pin supports.
The [simulation](../../examples/weather/simulation/src/main.alu) holds the
line low during a successful high write. It reads a high latch and a low
line, releases the line and samples high without a second write.

The [Chip A lamp](../../src/library/lamp.alu) requires LampWrite.
Its status register reports a write fault. It exposes neither the latch
nor the line level. The compiler rejects both read methods even when
the caller imports the traits and has LampWrite.

## Serial evidence

Can the receiver see the last frame as soon as the sender accepts it?

```sh
rg -n 'trait (Transmit|Receive|Drain)|SerialError' src/library/serial.alu
rg -n 'fn (exchange|send|drain|receive)|pending|available' tests/library/serial.alu
```

[Transmit](../../src/library/serial.alu) reports the accepted prefix.
[Progress](0158-trait-result-bounds.md) bounds its length. Drain
confirms transmission. Each operation has its own effect argument.
On failure, `SerialError.Known` reports a count for that operation
and the cause. `SerialError.Unknown` carries only the cause.

The [loopback](../../tests/library/serial.alu) has room for one
outgoing and one incoming frame. Sending two bytes accepts the first.
A receive before drain times out. Draining again with a full receiver
reports overrun and keeps the second frame pending. After the reader
takes the first byte, another drain delivers the second. Empty sends
and receives leave the pending data alone.

The model runs without host imports on both WASI targets. The
[ARM entry point](../../tests/library/board-hal.alu) uses LampWrite
to report the result. Chip A has no UART. The model tests the order
of operations and leaves physical transmission timing unverified.

## ADC, PWM and delay evidence

Does an invalid duty request overwrite the value waiting for the
next PWM cycle? Can an incompatible sensor start a delay?

```sh
rg -n 'fn regulate|fn exercise|nextCycle|pending' tests/library/control.alu
rg -n 'trait (Sample|Duty|Delay)' src/library
```

The [control loop](../../tests/library/control.alu) checks the ADC
format before touching the timer. The [sample](../../src/library/adc.alu)
is a raw i64 so a negative reading keeps its sign on 32-bit targets.
An endpoint must represent its whole input range in that type.
The driver needs a signed 12-bit input. A 10-bit input leaves the
timer, sensor and output untouched.

[Delay](../../src/library/delay.alu) takes a u64 nanosecond count.
The model advances a virtual clock. Zero leaves it unchanged and
an interval that would overflow returns `Range` before advancing.
[PWM](../../src/library/pwm.alu) uses [Ticks](0163-trait-values.md).
Zero and the full period apply at the next cycle. A request for
1,001 ticks on a 1,000-tick output fails. The next cycle still
applies the pending 350 ticks.

Both WASI profiles run the loop without host imports. On virtual ARM
the [entry point](../../tests/library/board-hal.alu) signals success
through the lamp. The ADC, timer and PWM are simulations. The test
cannot measure conversion accuracy, elapsed wall time or pin voltage.
