# 0223. Keep the event byte borrowed through DMA cancellation

Status: Accepted for virtual Chip A

Scope: [Platform requirements](README.md#platform-requirements)

## Question

Can the firmware overwrite `slot[0]` as soon as it requests cancellation?

```sh
rg -n 'EventDma|slot\[0\]' examples/weather/dma.alu src/adr_0071_host_environments
rg -n 'class EventDma|def access|def status|check_dma' examples/weather/verify.py
```

Follow the first [capture](../../examples/weather/dma.alu) through the
[board binding](../../src/adr_0071_host_environments/bindings.rs) to
[EventDma_capture](../../src/adr_0071_host_environments/chip_a.c).
The caller can read or overwrite the byte only after the call returns.
The source checker enforces the exclusive loan. To verify that device
access ends before return, follow the status read into the
[emulator](../../examples/weather/verify.py). The Alunan signature
alone cannot establish what the device does after a cancel command.

## Decision

Give [Chip A](0086-virtual-board.md) one DMA operation. It copies the
low byte of the event register into one byte of SRAM without clearing
the register. The caller needs the `EventDma` grant and exclusive loans
of both the [startup Events device](0124-device-loans.md) and destination.
The provider rejects any other slice length with false before touching
the device.
Only the provider derives an address from the slice. The caller cannot
select another register, supply a numeric address or retain a transfer
handle.

The provider uses aligned 32-bit registers at offsets from 0x40000000.

| Offset | Operation | Meaning |
| --- | --- | --- |
| 0x30 | Write destination | Publish the byte's address. |
| 0x34 | Write 1 | Start a new capture and discard the previous status. |
| 0x34 | Write 2 | Request cancellation if the caller passed true. Completion can win the race. |
| 0x38 | Read status | 0 means busy, 1 means complete and 2 means cancelled. |

The provider issues DMB before start and after it reads a terminal
status. Only status 1 or 2 releases the loans. Both acknowledge that
the device has stopped accessing the byte. The provider returns true
for completion. A cancelled capture returns false even if a write
already reached SRAM. A caller that needs a fresh sample must check
the result.

## Linked evidence and limits

Run `uv run verify.py` in [examples/weather](../../examples/weather/README.md)
after building the compiler. Unicorn runs the linked Thumb image.
The emulator checks the published address against the image's array
and rejects CPU loads or stores there until acknowledgement.

| First capture | Device action | Firmware status after a second, successful capture |
| --- | --- | --- |
| Early cancellation | Cancel before writing. The byte stays zero. | 1 |
| Write in flight | Write 3 after the cancel request, then acknowledge cancellation. | 2 |
| Late cancellation | Write 3 before the cancel request and report completion. | 0 |

In each case the firmware reads the first byte, writes 255 and lends
the same storage again. The emulator checks 255 at the second start.
The firmware checks that the second capture replaces it with 3. It
then passes a two-byte slice. The call must return false without any
register access.

Each virtual status read advances the device. It acknowledges within
two reads. The provider has no timeout that could release a live loan.
A device that never acknowledges would keep the caller in the loop.
Physical DMA needs independent evidence for progress, memory ordering,
cache visibility and the last possible bus access after cancellation.
This decision leaves asynchronous handles and concurrent
[interrupt delivery](0078-interrupts-and-concurrency.md) open.
