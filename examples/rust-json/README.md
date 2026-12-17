# Count errors in a JSON log

[The command](src/main.alu) lends a byte slice to
[`logs::errors`](logs/src/lib.rs). It expects one JSON array of strings.
The parser decodes escapes before counting messages that start with
`ERROR `, including the space. The sample contains two matches. An
`INFO` message with `ERROR` in the middle does not count.

A parse error returns the number of bytes consumed as
`RustError.Code`. The command checks a non-string entry at byte 18
and a second array at byte 3. The library rejects inputs larger than
`u32::MAX` bytes with code `u32::MAX` so both counts and offsets fit.

## Run with the locked crate

Install stable Rust and `nightly-2026-11-25`. Run these commands in
this directory with `alunan` on your path.

```sh
alunan explain --host --locked
CARGO_NET_OFFLINE=true alunan run --locked
```

The first command lets Cargo fetch `hifijson` 0.5.1 into Alunan's
private Cargo cache and verify its checksum against
[alunan.lock](alunan.lock). The second command uses the cached source
and exits with status 0 when all four cases pass.

## Trace the runtime requirement

The Rust adapter uses `#![no_std]`. Its [Cargo manifest](logs/Cargo.toml)
enables `alloc` and `std` on `hifijson`. Look for the path through
`logs` to `hifijson` under `Rust std runtime` in the host report.
Escaped strings can require an allocation.

[The command manifest](alunan.toml) permits std on the `logs` edge,
supplies the system allocator and accepts the
[native Rust runtime](../../docs/adr/0179-native-rust-std.md).
The import requires `Foreign<rust::logs>`, `Abort` and `Stall`.
Foreign code can use the authority of the process.
