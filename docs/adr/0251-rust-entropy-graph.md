# 0251. Grant native entropy to one locked Rust dependency graph

Accepted for arm64 macOS and arm64 and x86-64 Linux.

## Question

Why does the [duplicate key check](../../examples/rust-json-keys/src/main.alu)
need random bytes even though its JSON parser uses only `alloc`?

```sh
rg -n 'native-entropy|duplicate_keys|HashSet|hifijson|features' examples/rust-json-keys
rg -n 'NativeEntropy|check_entropy_graph|check_imports' src/adr_0091_cargo_integration*
(cd examples/rust-json-keys && ../../target/debug/alunan explain --host --locked)
```

Follow `duplicate_keys` into [keys](../../examples/rust-json-keys/keys/src/lib.rs).
The parser decodes escapes and preserves repeated object members.
The set treats `"id"` and `"\u0069d"` as the same key. Rust seeds the
default hasher in `HashSet::new()`. The resulting executable imports
`CCRandomGenerateBytes` on macOS and `getrandom` and `poll` on Linux.

## Decision

Keep the [direct grant](0232-rust-native-entropy.md) for a single
crate without Cargo dependencies. A linked import cannot identify the
crate that uses it. Extending `native-entropy = "keys"` to dependencies
would grant access to every library a future edit adds.

The [root manifest](../../examples/rust-json-keys/alunan.toml)
names the sole Rust dependency in `native-entropy.graph` and pins the
reviewed selection in `native-entropy.blake3`. The grant covers the whole
graph. A second Rust edge anywhere in the Alunan dependency tree fails
the check, even if it names the same crate.

The [resolver](../../src/adr_0091_cargo_integration.rs) requires an
existing, matching Rust selection in [alunan.lock](../../examples/rust-json-keys/alunan.lock),
even without `--locked`. The selection includes the requests, resolved
libraries and `Cargo.lock` with registry checksums. `Cargo.lock` can include
inactive dependencies and omits active features. For example, enabling
`std` on `hifijson` leaves this lock unchanged.

[check_entropy_graph](../../src/adr_0091_cargo_integration/metadata.rs)
hashes the selection and the target's active graph together. Each library
contributes its package, version, source, library target and path, active
features and named edges. Relative paths let a checkout move. The
[bridge](../../src/adr_0091_cargo_integration/bridge.rs) repeats the check
against the pinned nightly's private workspace before compiling.
[ADR 0258](0258-rust-entropy-sources.md) also pins local library inputs
in `native-entropy.sources`. Targets can share a grant when both the
graph and the local inputs match.

## Review and limits

The digest hides which edge changed. To review a change, remove the
grant and run `alunan check`. Resolution writes the new lock before the
native import check refuses entropy. Inspect the lock and the local
Cargo manifests. Restore the graph entry with `blake3 = ""` and run
`alunan check --locked`. The diagnostic lists the selected libraries,
features and proposed digest. After review, record the digest in the
manifest. Run the check again to review any changed local inputs before
updating `sources`. Confirm the grant in the host report.

The program still requires `Foreign<rust::keys>`, `Abort`, `Stall` and the
[std permissions](0179-native-rust-std.md). Foreign code retains ambient
process authority. Both the isolated link and the final executable
check reject unlisted imports. On Linux the bridge must import
`getrandom` for the grant to cover `poll`.

Run `cargo test --locked --test packages rust::` and
`sh tests/rust-std.sh`. The script runs both grant forms offline, then
checks that a local edit invalidates the graph grant. It removes each
grant and checks the denied import on each native target.
