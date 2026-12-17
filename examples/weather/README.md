# A weather station with two executable roots

Both programs call [station.sample](station/src/lib.alu). A reading
below 30 turns the lamp off. A reading of 30 or more turns it on.
Code 255 means the read failed. In that case the lamp stays untouched.

The [simulator](simulation/src/main.alu) lends a script and a lamp
to the handlers. After each cycle it checks the number of reads and
writes, the requested lamp state and the exact fault. A failed write
still counts as one attempt. Its manifest depends only on station. The
[firmware](firmware/src/main.alu) borrows the sensor port, lamp, IRQ0
and event register from
[virtual board startup](../../docs/adr/0124-device-loans.md). The same
generic driver calls [I2cWriteRead](../../src/library/i2c.alu) on either
port. The script expects command byte 1, returns 42 once and rejects
a second read. Its effect set is empty. The [chip endpoint](../../src/library/sensor.alu)
requires ProbeWrite for the transaction and ProbeRead for the result.

Both handlers pass their lamp to `station.setIndicator`. It only needs
[OutputPin](../../src/library/gpio.alu). The simulator also lets the
test read the output latch and sample the line. In `heldLow` the latch
reads high while the line reads low. Releasing the line makes it read
high without another write. The [Chip A lamp](../../src/library/lamp.alu)
requires LampWrite and reports write faults. It has no readback.

From the repository root run

```sh
cargo build --locked
cd examples/weather
alu=../../target/debug/alunan
"$alu" run --locked -p simulation
"$alu" check --locked --workspace --target thumbv6m-none-eabi
"$alu" explain --locked --host -p firmware --target thumbv6m-none-eabi
```

Checking firmware for macOS or WASI should reject the board requests.
Checking the workspace for ARM accepts the simulator because it needs
no services. Building an ARM executable also requires a board layout.
Only the firmware selects one.

## Run the cross-target checks

Put Zig 0.14.1, wasm-tools 1.264.0, Wasmtime 51.0.0 and uv on PATH.
Run `uv run verify.py` from this directory. The script builds and
executes the simulator as WASI 0.2.12 and 0.3.3 components. These
commands import no host services. The command result distinguishes
zero from nonzero status.

The script also builds the ARM ELF and loads its flash segments in
Unicorn. It starts with dirty SRAM and follows the vector table. Each
of 80 runs checks register addresses, widths, access order and status.
The cases combine five inputs and four event patterns with four IRQ0
schedules. The emulator enters the linked vector immediately, later
in the enabled window, twice, or never. It checks the acknowledgement
mask and the handler's stack pointer before resuming the foreground.
Three more runs inject arbitration loss. Each checks that the controller
stops issuing commands and leaves the lamp alone. Three runs of
[retry.alu](retry.alu) lend the same port to a second handler after
arbitration loss. The second call must report `Unavailable` without
touching the controller. Only then does the program report the
[first loss](../../docs/adr/0160-enum-causes.md) in the status register.
Values 1, 2 and 3 indicate the write address, command and read address
respectively. The firmware still reports status 1 for any read failure.

Three cases inject a lamp fault. Readings 29 and 30 each produce one
write, one status read and exit status 3. Reading 255 produces status
1 without touching either lamp register.

Two runs of [rebind.alu](rebind.alu) check that IRQ0 releases the
state before the foreground reads it. One run latches another event
during that read. Only the next binding sees the new flag. The
other run delivers a stale interrupt and expects no second write.

[dma.alu](dma.alu) requests cancellation and then lends the same byte
to a second capture. The emulator schedules a write before the request,
a write during cancellation, or no first write. It rejects CPU access
to the byte until the [device acknowledges](../../docs/adr/0223-scoped-event-dma.md)
completion or cancellation. The second capture must succeed in all
three runs.

The [driver program](../../tests/library/board-hal.alu) runs serial
loopback, I²C and SPI transactions and an ADC to PWM control loop.
It signals success through the virtual lamp. Both bus simulations
exercise a failed transfer and failed cleanup in the same call.
They then check that another device cannot use the controller until
recovery.

The script relinks the firmware with four incorrect layouts in a
temporary directory. Alunan must reject misplaced code, a stack
overlap and incorrect addresses for the startup copy and clear.
Each failure must leave the previous executable intact.
Run the firmware build with `--trace` to see the static stack bound.
This virtual board has no nested interrupts or physical bus timing.
Never flash this image onto a physical board.
