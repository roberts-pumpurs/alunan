# Call a Rust checksum from Alunan

Both commands call [the same Rust function](checksums/src/lib.rs).
It adds the bytes modulo 2^32. The bytes 1, 0, 255 give 256 and an
empty slice gives 0. Both commands exit with status 0 on success.

The [foreign command](src/main.alu) declares
`Foreign<rust::checksums>, Abort, Stall` on the helper and on `main`.
After the last use of a shared slice it changes the first byte and
checks that the new sum is 257. Moving the write above the call
violates the loan.

The [reviewed command](src/bin/reviewed.alu) forbids allocation,
waiting, suspension, nontermination, panic, abort and raising an error.
The compiler checks the [admission record](../../src/adr_0091_cargo_integration/bridge/admission.rs)
before accepting those promises.

## Run both commands

Use rustup with stable Rust and the pinned nightly. On arm64 macOS,
install the Command Line Tools. Linux builds require Zig and the
nightly Rust target for the selected architecture. From the repository
root run

```sh
rustup toolchain install nightly-2026-11-25 --profile minimal
cargo build --locked
cd examples/rust-checksum
alu=../../target/debug/alunan
"$alu" check --locked
"$alu" explain --host --locked --bin reviewed
"$alu" build --locked
"$alu" run --locked --bin rust-checksum
"$alu" run --locked --bin reviewed
```

Search the host report for `Generated Rust sources`. In that directory,
`alunan_adapter_0/lib.rs` contains the typed call and `lib.rs` converts
the pointer and length into a slice. Cargo compiles a private copy.
Editing an inspection copy cannot change the executable.

## What the review covers

The compiler admits the public re-export `byte_sum::digest` of
`sum::hash` in the local package `byte-sum` version 0.1.0.
The [manifest](alunan.toml) enables only `digest` and leaves defaults
off. The crate has no dependencies or build script. The review applies
to the optimized core bridge with panic set to abort on arm64 macOS,
arm64 Linux and x86-64 Linux. The compiler checks the rustc commit.
It hashes the crate manifest, library source, bridge generator, build
checks, allocator source, Cargo metadata reader, workspace generator,
signature mapping and rustdoc reader in that order. The record pins
the BLAKE3 hash of the nine binary hashes. The bridge uses ThinLTO.
An independent [allocating dependency](../../docs/adr/0130-rust-system-allocator.md)
can share the adapter. The reviewed checksum still requires a core
ceiling and never calls the allocator.

The call lends one shared slice for its duration. A nonempty Alunan
slice lies within a live allocation on these targets and its byte
length fits in `isize`. The bridge checks the length and passes the
original address. For zero length it uses Rust's empty slice. The
function visits each byte once, widens it to u32 and uses wrapping
addition. It retains no reference, allocates nothing and calls no host
service. Neither indexing nor addition can panic in this loop.

This is a source review. It relies on the selected compiler, core
library and native ABI. Changing the implementation while keeping the
signature and lockfile makes the reviewed command fail admission.
The foreign command still requires all three effects. Run
`cargo test --locked --test packages rust::` at the repository root
to exercise these cases.
