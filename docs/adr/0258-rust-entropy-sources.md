# 0258. Pin local Rust inputs for native entropy

Accepted for arm64 macOS and arm64 and x86-64 Linux.

## Question

Can the [duplicate key check](../../examples/rust-json-keys/src/main.alu)
keep its entropy grant if a Rust edit changes how it counts keys?

```sh
rg -n 'native-entropy|duplicate_keys|duplicates \+=' examples/rust-json-keys
rg -n 'local_manifests|local_inputs|check_sources' src/adr_0091_cargo_integration
(cd examples/rust-json-keys && ../../target/debug/alunan explain --host --locked)
```

Follow `duplicate_keys` into [keys](../../examples/rust-json-keys/keys/src/lib.rs).
Changing `duplicates += 1` to `duplicates += 2` used to pass both
`check --locked` and `build --locked`. The program then exited with code 1.
The edit kept the same [graph](0251-rust-entropy-graph.md), lockfile and
native imports.

## Decision

Keep the graph check before compilation. Require a second BLAKE3 digest,
`rust.native-entropy.sources`, when the bridge builds local libraries
under a graph grant. The [manifest](../../examples/rust-json-keys/alunan.toml)
can keep its graph digest when only the implementation changes.

[Cargo metadata](../../src/adr_0091_cargo_integration/metadata.rs)
identifies the active local libraries, including transitive dependencies.
For each one, the [bridge](../../src/adr_0091_cargo_integration/bridge/units.rs)
reads its manifest and the files that the pinned rustc lists in the
compiled library's dep-info file. This covers modules and included data
even outside the crate directory. A manifest can change the Rust edition
without changing the lock. Editing a comment in that manifest also
requires review. An unused sibling file does not.

Each distinct input name maps to the BLAKE3 digest of its bytes.
Use paths relative to the Alunan root so a checkout can move. Keep the
names rustc used for symlinks. Resolving both names to their destinations
would hide a swap between two included files. Hash the sorted map with
the version tag `native-entropy-sources-v1`. Targets can share a grant
when they select the same graph and inputs.

The bridge runs before Alunan consults its check cache. It reads the
inputs again for the final archive and compares both builds' evidence.
The digest assumes a stable checkout during compilation. [ADR 0267](0267-rust-entropy-environment.md)
checks the names of compile-time environment inputs separately.
Neither check constrains how foreign code uses entropy at runtime.

## Review

Run `alunan check --locked` with the old grant. A missing or stale
`sources` value makes the check print the selected paths, file hashes
and proposed digest. A hash cannot explain an edit. Compare those files
with the reviewed revision before updating `sources`. Run
`alunan explain --host --locked` to see the accepted inputs and grant.

Registry packages already have checksums in the locked selection.
The generated adapters have no local library entry. The separate
[byte-sum admission](../../src/adr_0091_cargo_integration/bridge/admission.rs)
checks a private copy of that crate and pins the bridge implementation.
It cannot cover a graph grant. The direct grant and the native import
checks retain their [existing rules](0232-rust-native-entropy.md).

Run `cargo test --locked --test packages rust::rust_entropy_graph` and
`sh tests/rust-std.sh` to check the review and the native targets.
