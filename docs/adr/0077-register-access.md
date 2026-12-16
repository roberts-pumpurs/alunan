# 0077. Bind volatile accesses to register operations

Status: Proposed

Scope: [Platform requirements](README.md#platform-requirements)

The provider and backend must preserve the accesses described here.
The chip API is provisional. No public volatile syntax is proposed.
See the [hardware review](reviews/hardware.md#adr-0077-register-access).

## Context

Can acknowledging an overrun on SPI0 also clear a pending transfer
event? Can the optimizer reuse an earlier status read?

```sh
rg -n 'ackOverrun|EVENTS|pendingEvents' docs/adr/0077-register-access.md
rg -n 'DeviceQuery|DeviceWrite' docs/host/registry.md
rg -n 'canonical|alias' docs/adr/0074-trusted-declarations.md
```

Follow the call to the chip operation, then find the register by name
and offset in the provider description. Check the write mask against
the silicon revision's manual and errata. A search for a numeric address
misses callers that use the chip API. The example below uses an invented
register map so that the expected accesses can be checked by hand.

## Decision

Give the [chip package](0075-hardware-packages.md) named operations on
an exclusively borrowed peripheral. Only an [admitted provider](0074-trusted-declarations.md)
can issue a memory-mapped I/O access. Keep the volatile load or store
inside that binding. Ordinary code cannot turn an integer into a device
capability, borrow a register as ordinary memory or cast a register
block to a struct. A [portable driver](0076-portable-hardware-interfaces.md)
continues to borrow its configured endpoint.

### An event register

Illustrative Chip A has a little-endian SPI0 block. Its EVENTS register
at offset 0x10 accepts aligned 32-bit accesses only. Bit 0 reports
transfer completion. Bit 1 reports overrun. A read samples both flags
without changing them. Writing one clears the corresponding flag.
Writing zero leaves it alone. Bits 2 through 31 require zero on write.

```text
// Chip package signatures. The provider supplies the access sequences.
pub fn pendingEvents<I>(spi: &mut Spi0<I>) -> Events
    needs DeviceQuery<SPI0, I>
    forbids Wait, Suspend, Stall, Alloc, Panic, Abort

pub fn ackOverrun<I>(spi: &mut Spi0<I>)
    needs DeviceWrite<SPI0, I>
    forbids Wait, Suspend, Stall, Alloc, Panic, Abort
```

| Operation | Required access sequence | Result |
| --- | --- | --- |
| `pendingEvents` | Load 32 bits once at SPI0 + 0x10. Mask the returned integer with 0x03. | Owned snapshot. Decoding it again issues no access. |
| `ackOverrun` | Store 0x00000002 once at SPI0 + 0x10. | The processor issued the acknowledgement. No read or completion wait. |

These [execution restrictions](0081-execution-restrictions.md) assume
the specific accesses above need no blocking synchronization. The
provider must establish that property before a restricted callback
can use them. Volatility alone gives no such guarantee.

With both flags set, reading 0x03 and writing it back clears both.
Writing 0x02 preserves bit 0. A new overrun can coincide with the
acknowledgement. The chip determines which action wins. This interface
makes no promise to count individual events.

### Device effects

Use the [registered effects](../host/registry.md) for what the operation
does to the device. Bind each to the canonical resource and grant
identity. A register offset carries no authority.

| Operation | Required effects on the device |
| --- | --- |
| Inspect status without changing it | `DeviceQuery` |
| Read status and clear the reported flags as a side effect | `DeviceQuery` and `DeviceWrite` |
| Consume a receive FIFO entry | `DeviceRead`. Consumption belongs to the transfer. |
| Submit a transmit FIFO entry or acknowledge an event | `DeviceWrite` |
| Set a mode or divisor | `DeviceConfigure` |
| Drain pending output to a documented completion point | `DeviceFlush` |

A provider must describe all side effects. Include additional effects
for independent actions, such as a FIFO read that also acknowledges
an unrelated fault. A helper that calls separate query and configure
operations propagates both. A provider's internal bus cycles implement
the admitted contract. They add no permission for the caller to issue
those cycles separately. Reject a binding whose behavior exceeds the
registered contract. Volatility adds no grant.

### What the provider must describe

Record the following alongside the admission evidence for each operation.

* Identify the canonical device instance, all alias windows, base
  mapping, region length, required memory attributes, privilege,
  clock, power and reset state. State who maintains these conditions
  for the duration of the loan.
* Give each register's offset, access width, alignment, byte order,
  permitted directions and any array count and stride. Specify the
  sequence for split registers, including which access latches a value.
* Give the readable and writable fields, legal encodings, reserved bit
  rules and the action each read or write triggers. Include interactions
  with other registers and autonomous changes by the device.
* List the ordered accesses, required barriers, completion condition,
  failure outcomes and the state available to the caller after failure.
  Cite the manual revision, register table and applicable errata.

[CMSIS-SVD register descriptions](https://arm-software.github.io/CMSIS_5/SVD/html/elem_registers.html)
can supply field actions such as clear on read and clear on writing one.
Review generated declarations against the manual. Omit an operation if
the available evidence cannot establish its behavior.

Check fixed offsets, alignment, masks and ranges at provider admission.
For an indexed bank, prove the index is in range and that the entire
access fits without address overflow. Check dynamic inputs before the
first access and reuse a validated index while the bank stays valid.
Decode raw reads as unsigned integers. Preserve unknown field encodings
as data or return an explicit error. Never load arbitrary bits directly
into a Boolean or enum with invalid representations.

Use one owner for every alias of a physical block, including set and
clear windows. A split into independent pins must still account for
shared configuration words. If two pin operations can overwrite each
other's changes, retain the shared word under one owner or supply an
admitted atomic update operation. An exclusive loan only excludes
competing borrowers. It cannot stop peripheral updates, interrupt
handlers or another processor.

### Legal updates

Expose only operations whose full sequence is valid for the register.

* Give a destructive read a consuming name such as `takeEvents`.
  Never read it for formatting, diagnostics, verification or a debugger
  view generated by the language tools. Format a captured snapshot.
* For a write-only register, construct the complete legal word before
  issuing the store. Reject an update that needs unknown preserved bits.
* Permit read, modify and write only when the read is harmless, the
  written fields accept the resulting values and no intervening writer
  can cause a lost update. Require evidence for all three conditions.
  Prefer a documented set or clear alias when available.
* For mixed fields, specify the write value for every bit. For example,
  clear-on-one flags need zeros during a neighboring mode update.
  Reject a generic `modify` operation if any field lacks a safe rule.

### Volatile execution and completion

For each executed access preserve its address, direction, width, count
and order relative to other volatile accesses on the same execution
path. Keep an unused read. Issue a new read on every executed poll.
Forbid speculation onto a path that skips the access, merging adjacent
stores, splitting a single access, widening it or replacing a sequence
with an ordinary memory copy. Reject a target that cannot emit the
required access. A documented pair of 32-bit reads is a separate
contract from one 64-bit read.

These rules govern compiler output. They give no cross-thread
synchronization, ordering of ordinary memory, indivisibility across
bus masters or guarantee that a peripheral has acted. The
[LLVM volatile rules](https://llvm.org/docs/LangRef.html#volatile-memory-accesses)
allow motion relative to ordinary memory. Check the final machine
instructions as well as the compiler's intermediate representation.

The provider must establish the mapping and instruction sequence for
the promised device order. Specify compiler ordering constraints and
processor barriers separately where the operation orders ordinary
memory against device access. A barrier alone cannot prove that a
transmitter has finished sending a frame.

Distinguish a store issued by the processor, a write received by the
device and an operation completed by the peripheral. For example, a
bridge can buffer a [posted write](https://docs.kernel.org/driver-api/device-io.html).
Use a readback only if the platform documents that it drains the write
and the chosen register is safe to read. A serial `drain` still needs
the transmitter's completion condition. Reject a binding that promises
a stronger result than its sequence establishes.

### Failure and progress

Require the mapping and device state to remain valid through the last
access. Consume or invalidate dependent endpoints before reset, power
down or unmapping. Where a fault can occur, document whether the
platform can recover and what progress it can establish. Expose a
recoverable failure through [Result](0009-recoverable-errors.md).
A fatal machine fault cannot implement a promised recoverable error.
Do not retry a destructive read or command after uncertain progress.

A bounded poll returns a timeout when its budget expires. Specify
whether the budget counts attempts or measures elapsed time. Include
the clock effect for a measured deadline. An unbounded polling loop
requires [Stall](0045-termination.md). A timeout leaves the device in
the documented failure state. Require recovery before reuse if the
operation can still be active.

## Checks for the prototype

Apply the same admission and source checks in `alunan check`, build
and run. Keep fixed register facts out of runtime storage under
[ADR 0032](0032-compile-time-enforcement.md).

1. Start EVENTS at 0x03. Trace `ackOverrun` in a device model. Require
   one 32-bit store of 0x02, zero loads and a final value of 0x01.
   Reject a caller with only a query grant.
2. Return different words on successive reads. Discard the first
   snapshot and decode the second twice. Inspect optimized output
   for exactly two loads. Take a branch that skips both and expect none.
3. Reject a misaligned offset, an unsupported access width and an
   overlapping owner through a register alias. Supply an out-of-range
   runtime index and observe zero device accesses.
4. Reject a query-only binding for a clear-on-read register. Reject
   an update that writes sampled event flags back into a mixed word.
5. Model a posted store with a busy transmitter. Require `drain` to
   wait past write delivery. Exhaust a three-attempt budget and
   observe exactly three status loads and a timeout.
6. For each admitted target, compare optimized machine accesses and
   barriers with the declared sequence. Verify device-visible ordering
   and completion on the supported hardware. A model alone cannot
   establish either property.
