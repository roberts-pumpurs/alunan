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
`std::board::chipA`. These singleton services identify one virtual
device of each kind. Reject them on other targets. The architecture
alone supplies no board. Require the admitted startup and memory
layout to produce a firmware image.

The [layout](../../src/adr_0071_host_environments/chip_a.ld) reserves
128 KiB of flash at 0x08000000 and 32 KiB of SRAM at 0x20000000.
The vector table supplies the initial stack pointer and Thumb entry.
Startup copies initialized data and clears BSS. The linker leaves at
least 8 KiB for stack. That reservation gives no proof of worst-case
stack use. A write of the command status completes a run.

All register accesses are aligned, little-endian 32-bit operations at
offsets from 0x40000000.

| Offset | Operation | Contract |
| --- | --- | --- |
| 0x00 | ProbeRead.sample | Low byte contains the sample. The driver treats 255 as failure. |
| 0x04 | LampWrite.set | Write 0 for off and 1 for on. |
| 0x10 | EventsQuery.overrun | Read bit 1. Bit 0 reports completion. |
| 0x10 | OverrunAck.clear | Write exactly 2, then issue DSB. Preserve completion. |
| 0x14 | LineConfigure.enable, disable | Write 1 or 0. Disable ends with DSB. |
| 0x18 | LineConfigure.pending | Read the scripted pending indication. |
| 0x1c | Startup completion | Write the command status. |

The virtual device delivers at one explicit sample point. The
[chip helper](../../examples/weather/chip-a/src/lib.alu) enables the
line, checks pending, calls the named callback at most once, disables
the line and reborrows the flag for the foreground. The callback
must exclude waiting, suspension, unbounded work, allocation, panic,
abort and escaping raises. Nothing retains a pointer across that call.

The absence of asynchronous delivery makes the trace reproducible.
It cannot prove interrupt exclusion on silicon. Keep the preemptive
[borrowed binding](0078-interrupts-and-concurrency.md) unavailable
until a concrete provider verifies routing, alias exclusion, stack,
nesting and teardown as required by the [hardware review](reviews/hardware.md).
