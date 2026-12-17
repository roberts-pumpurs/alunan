# Run a WASI command with one TCP peer

Use this host when the component must stay within its loopback grant even
if it ignores the guest check. The separate `alunan run` path still uses
the Wasmtime CLI and trusts the generated adapter.

Run these commands from the repository root with Rust, Zig and
`wasm-tools` on your path. The host builds its own copy of Wasmtime.

```sh
cargo build --locked
cargo build --locked --manifest-path hosts/wasi-loopback/Cargo.toml
```

## Check both targets with local listeners

```sh
cargo test --locked --manifest-path hosts/wasi-loopback/Cargo.toml
python3 -Bu hosts/wasi-loopback/test.py
```

The Python test starts its own peers on temporary ports. Pass a compiler
path as its first argument to use a different build.

## Run your program

Build your source for `wasm32-wasip2` or `wasm32-wasip3`. Start the peer
your program expects. Replace `8080` with its port.

```sh
target/debug/alunan build --target wasm32-wasip3 client.alu -o target/client.wasm
ALUNAN_WASI_CONNECT=127.0.0.1:8080 hosts/wasi-loopback/target/debug/alunan-wasi-loopback target/client.wasm
```

Use a decimal port from 1 through 65535 without leading zeroes. The host
passes only this environment entry. It leaves standard input closed,
discards guest output and grants no directories. Components can still
import Wasmtime’s default clocks and random sources. The command returns
status 0 for success or 1 for failure. Invalid grants, host errors and
traps return 2. A guest can handle a denied connect and return success.

The grant allows repeated connections to that address. Verify which
process owns the port. The host sets no resource limits or deadlines.
See [ADR 0282](../../docs/adr/0282-wasi-loopback-host.md) for the socket
checks and the limits of Wasmtime's experimental WASI 0.3 support.
