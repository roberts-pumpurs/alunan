# 0086. Verify Chip A firmware against a virtual board

Status: Accepted for the prototype

Scope: [Platform requirements](README.md#platform-requirements)

## Question

If completion and overrun arrive together, which bit does the firmware
clear? Can an event reach local state after the handler returns?

```sh
rg -n 'overrun|withLine|ackOverrun|takeOverrun' examples/weather
rg -n 'REG32|dsb|_stack_top' src/adr_0071_host_environments
```

Follow the firmware through the board and chip packages. The Alunan
code chooses when to acknowledge. The pinned provider chooses the
register, access width and write mask. The [emulator](../../examples/weather/verify.py)
checks the accesses in the linked image.

## Decision

Use the illustrative [Chip A](0077-register-access.md) as a virtual
device. A command explicitly requests each fixed service from
`std::board::chipA`. The sensor, lamp, event register and IRQ0 require
[exclusive device loans](0124-device-loans.md). Reject these requests
on other targets. The architecture
alone supplies no board. Require the admitted startup and memory
layout to produce a firmware image.

The [layout](../../src/adr_0071_host_environments/chip_a.ld) reserves
128 KiB of flash at 0x08000000 and 32 KiB of SRAM at 0x20000000.
The vector table supplies the initial stack pointer, Thumb entry and
IRQ0 at slot 16 when the program uses withLine. Startup copies
initialized data and clears BSS. The linker leaves at least 8 KiB
for stack. A write of the command status completes a run.

The [image check](../../src/adr_0078_interrupts.rs) compares the
vectors in flash with the ELF entry and function symbols. It checks
that executable code lies in flash and that the startup copy and
clear ranges match the RAM segments below the stack. It rejects
overlapping loads. The [layout tests](../../examples/weather/verify.py)
move code past flash, place BSS inside the stack and change each
startup range independently. A failed build keeps the previous image.

The checker sums the static frame sizes in
the linked image. Since ordinary calls form an acyclic graph and tail
transfers become jumps, this overestimates one context. Count the sum
twice for foreground and interrupt code, then add 36 bytes for the
exception frame and alignment. Reject missing frame data or a bound
above 8192 bytes. The weather build with Zig 0.14.1 reported 244 bytes.
A large image can fail this conservative test even if its largest
functions run on disjoint paths.

The [SPI test](../../tests/library/spi.alu) copies a list of structs.
Zig 0.14.1 lowered an aggregate copy to `__aeabi_memcpy`. The library
routine lacked a stack size, so the image check rejected the build.
[Startup](../../src/adr_0071_host_environments/startup.c) compiles
the copy loop with the firmware's stack metadata. Volatile stores
prevent the compiler from replacing the loop with a call to itself.

The linker keeps symbols and frame sizes. Dropping debug sections
and aligning segments to four bytes reduced the ELF file from
1,041,168 to 2,696 bytes. Both builds load the same 672 bytes into
flash at identical addresses.

All register accesses are aligned, little-endian 32-bit operations at
offsets from 0x40000000.

| Offset | Operation | Contract |
| --- | --- | --- |
| 0x00 | ProbeRead.sample | Low byte holds the last completed sample. The driver treats 255 as failure. |
| 0x04 | LampWrite.set | Write 0 for off and 1 for on. |
| 0x08 | LampWrite.set | Read once after each write. Bit 0 reports a failed write. |
| 0x10 | EventsQuery.overrun | Read bit 1. Bit 0 reports completion. |
| 0x10 | OverrunAck.clear | Write exactly 2, then issue DSB. Preserve completion. |
| 0x14 | LineConfigure.enable, disable | Write 1 or 0. Disable ends with DSB. |
| 0x1c | Startup completion | Write the command status. |
| 0x20 | Address | Issue START with 0x90 for write. Issue repeated START with 0x91 for read. |
| 0x24 | Arbitration status | Bit 0 reports loss after an address or command byte. |
| 0x28 | Command | Write 1 to select the identification register. |
| 0x2c | Receive | Write 1 to latch one byte, send NACK and issue STOP. |

## Lamp completion

Can a failed lamp write cause a second sensor read? Search for
`Fault.Write` in the [firmware](../../examples/weather/firmware/src/main.alu)
and [station](../../examples/weather/station/src/lib.alu). Follow
`setIndicator` through the [lamp's OutputPin implementation](../../src/library/lamp.alu)
to `LampWrite.set`.
Follow `LampWrite_set` in the [provider](../../src/adr_0071_host_environments/chip_a.c)
to see which status bit it checks. The virtual lamp completes each
request synchronously. A false result means the provider cannot confirm
the new state. The operation makes no promise about the previous state.

The firmware reports status 3 after one failed write. It reports 1
for a read failure and 2 for an overrun. Neither earlier failure
accesses the lamp. The emulator checks both on and off requests and
injects a lamp fault alongside an invalid sensor code to check ordering.

## Sensor endpoint

Can the driver select a different sensor? Search for
`I2cWriteRead` in [the station](../../examples/weather/station/src/lib.alu)
and [Chip A](../../src/library/sensor.alu). Follow
`ProbeWrite_request` in the [provider](../../src/adr_0071_host_environments/chip_a.c)
to see the fixed seven-bit address 0x48. The driver never receives a
controller or an address. The endpoint accepts command byte 1 and
a one-byte destination. It rejects every other shape before bus access.

ProbeWrite issues the complete transaction. ProbeRead reads the latch.
After arbitration loss the provider stops issuing commands immediately.
The port wraps [TransferError.ArbitrationLost](0160-enum-causes.md)
in `BusError.Transfer`. It reports zero confirmed bytes in the write
address, command or read address phase. Later valid calls
return `BusError.Unavailable`. The [emulator](../../examples/weather/verify.py)
injects loss at each of the three arbitration checks. It requires no
STOP, sample read or lamp write on these paths. The virtual controller
completes each command synchronously. These checks cover one endpoint
and one caller. Sharing a bus between live owners needs a separate rule.

## IRQ0

The virtual controller starts masked. It serves one line on one core
and serializes entries. The [binding](../../src/adr_0071_host_environments/line.inc)
publishes the callback and its loan before enabling delivery. The
provider orders publication with DMB, then completes the register
write with DSB and ISB. A short foreground window permits delivery.
After disabling the line and completing the barriers, it clears the
context pointer and lends the state to the foreground callback.
Only this provider can enable or disable the line. The callbacks
must exclude waiting, suspension, unbounded work, allocation, panic,
abort and escaping raises. The [source checks](../../tests/packages.rs)
also require the callback's own device effects.

The emulator pauses the foreground at an instruction boundary, saves
the register context, reserves the exception frame and runs the linked
IRQ0 vector on the interrupted stack. It checks stack restoration,
then resumes the foreground. A second delivery sees the flag left
by the first. Writes of 2 clear overrun while preserving completion.
While disabled, the controller retains device flags and cannot
enter the handler. In [rebind.alu](../../examples/weather/rebind.alu)
the emulator injects an overrun between the foreground read and
clear. Only the next binding acknowledges it. With no new flag,
the second entry returns without an acknowledgement.

This verifies a single virtual route with no nested delivery. The
[hardware review](reviews/hardware.md) still requires evidence for
routing, alias exclusion, device ordering and teardown on silicon.
