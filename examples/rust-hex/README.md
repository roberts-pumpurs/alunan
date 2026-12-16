# Decode hex in place through a Rust import

The [Alunan command](src/main.alu) lends a subrange to a
[core-only Rust decoder](codec/src/lib.rs). The decoder writes one
byte for each complete pair of hex digits. It returns the decoded
length or the input offset where decoding stopped.

With `[37Fa213D]`, Alunan lends just the eight digits. It checks all
four decoded bytes and both surrounding brackets. With `FE0z`, the
first byte changes to 254 before the decoder rejects the last digit.
The caller receives `RustError.Code(3u32)` through `?`. An empty
input succeeds with length zero.

Use the [checksum toolchains](../rust-checksum/README.md#run-both-commands).
From the repository root run

```sh
cargo build --locked
cd examples/rust-hex
alu=../../target/debug/alunan
"$alu" check --locked
"$alu" explain --host --locked
"$alu" build --locked
"$alu" run --locked
```

The command exits with status 0 when all three cases pass.
`explain --host` shows the inferred signature and the path to the
Rust adapter. Run `"$alu" dump-c --locked` to inspect how the caller
[checks the result tag](../../docs/adr/0128-rust-error-codes.md#native-boundary).
