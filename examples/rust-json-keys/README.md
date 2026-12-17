# Count duplicate JSON keys

[The command](src/main.alu) checks one JSON object at a time.
[The Rust function](keys/src/lib.rs) counts each occurrence of a
top-level key after the first. It decodes escapes before comparing
keys. A nested object has its own keys.

The parser accepts up to 32 levels including the root and scalar values.
On a parse failure the function returns the number of bytes consumed.
A non-object returns error code zero. An input longer than `u32::MAX`
bytes returns error code `u32::MAX`.

Run these commands here with Alunan on PATH, stable Rust and
`nightly-2026-11-25` installed. The first command can fetch the locked
`hifijson` crate. The second exits with status zero if all cases pass.

```sh
alunan explain --host --locked
CARGO_NET_OFFLINE=true alunan run --locked
```

The [manifest](alunan.toml) grants the [locked Rust graph](../../docs/adr/0251-rust-entropy-graph.md)
native entropy for the default `HashSet` hasher. The `sources` digest
pins [the local inputs](../../docs/adr/0258-rust-entropy-sources.md).
After editing `keys`, run `alunan check --locked` and review the listed
files before updating `sources`. The [environment check](../../docs/adr/0267-rust-entropy-environment.md)
also rejects `env!("CARGO_MANIFEST_DIR")` because a move can change
its value without changing those files. Changing the grant to
`native-entropy = "keys"` fails because `keys` depends on `hifijson`.
