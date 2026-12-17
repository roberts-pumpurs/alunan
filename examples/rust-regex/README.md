# Count alerts in a byte log

[The Rust function](alerts/src/lib.rs) builds a `regex::bytes::RegexSet`
once per log. It counts each line that starts with `ERROR ` or starts
with `WARN ` and contains the word `timeout`. Both prefixes include a
space. The warning pattern uses ASCII word boundaries and accepts
arbitrary bytes before the word. The count stops at `u32::MAX`.

Run these commands here with Alunan on PATH, stable Rust and
`nightly-2026-11-25` installed. The first command can fetch the
[locked crates](alunan.lock). [The command](src/main.alu) exits with
status zero when all five counts match.

```sh
alunan explain --host --locked
CARGO_NET_OFFLINE=true alunan run --locked
```

[The library](alerts/Cargo.toml) enables only the `std` feature of
`regex`. In the host report, follow `alerts` through `regex` to
`regex-automata` and `regex-syntax` under `Rust std runtime`.
The [root manifest](alunan.toml) raises the default `core` ceiling
to `std` and grants the system allocator and native std imports.

The Rust bridge also imports `CCRandomGenerateBytes` on macOS and
`getrandom` and `poll` on Linux. The entropy grant pins the
[dependency graph](../../docs/adr/0251-rust-entropy-graph.md) and
[local inputs](../../docs/adr/0258-rust-entropy-sources.md).
Enabling `perf-backtrack` changes the graph even when the lock stays
the same. Editing a pattern changes only the local input digest.
