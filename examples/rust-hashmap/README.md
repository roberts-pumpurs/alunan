# Count the most frequent word

The [command](src/main.alu) checks the highest word count for repeated
words, whitespace and distinct words. [The Rust function](counts/src/lib.rs)
borrows the input slices as keys in a `HashMap`. It returns zero for
empty input and caps counts at `u32::MAX`.

Run from this directory with Alunan on PATH, the native linker and
Rust `nightly-2026-11-25` installed.

```sh
alunan explain --host --locked
alunan run --locked
```

The [manifest](alunan.toml) grants `counts` access to
[native entropy](../../docs/adr/0232-rust-native-entropy.md) for the
default hasher. Remove `native-entropy = "counts"` and run
`alunan check --locked` to see which target import needs it.
