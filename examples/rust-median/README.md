# Compute a median with Rust's allocator

The [Alunan program](src/main.alu) lends four bytes to a
[Rust function](stats/src/lib.rs). Rust copies the samples into a
vector, selects the lower median and drops the vector before returning.
The caller checks that the result is 4 and the first input byte is
still 13. Empty input returns error code 1. A failed reservation
returns code 2.

The [manifest](alunan.toml) permits `alloc` for the stats dependency
and selects the [system allocator](../../docs/adr/0130-rust-system-allocator.md)
for this root. Removing either declaration makes the check fail.
Alunan still requires the caller to declare `Foreign<rust::stats>`,
`Abort` and `Stall`.

Install the [same toolchains as the checksum example](../rust-checksum/README.md#run-both-commands).
From the repository root run

```sh
cargo build --locked
cd examples/rust-median
alu=../../target/debug/alunan
"$alu" check --locked
"$alu" explain --host --locked
"$alu" run --locked
```

The command exits with status 0 on success. The host report names
the allocating dependency and the generated provider.
