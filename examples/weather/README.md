# A weather station with two executable roots

Both programs call [station.sample](station/src/lib.alu). A reading
below 30 turns the lamp off. A reading of 30 or more turns it on.
Code 255 means the read failed. In that case the lamp stays untouched.

The [simulator](simulation/src/main.alu) supplies a script and a byte
of local storage. Its manifest depends only on station. The
[firmware](firmware/src/main.alu) supplies a port and a lamp backed by
the [virtual board](../../docs/adr/0086-virtual-board.md). The same
generic driver reads either port. The script's effect argument is empty.
The firmware's is ProbeRead.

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
of 40 runs checks register addresses, widths, access order and status.
The cases combine five sensor inputs, four event bit patterns and two
pending indications. The emulator supplies the register values and
records writes. It does not model preemption, bus latency or real
silicon. Never flash this image onto a physical board.
