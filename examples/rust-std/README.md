# Count distinct words in a Rust set

[The command](src/main.alu) lends bytes to [a Rust library](words/src/lib.rs).
It checks repeated words, empty input and different ASCII separators.
The set stores borrowed slices and drops them before returning.

Run from this directory with the compiler on PATH and Rust
`nightly-2026-11-25` installed.

```sh
alunan explain --host --locked
alunan run --locked
```

[The manifest](alunan.toml) permits std on the words edge, supplies the
system allocator and accepts the [native runtime](../../docs/adr/0179-native-rust-std.md)
for this command. Removing `native-std` must block the locked command.
Foreign Rust code has the authority of the process.
