# 0092. Discover Rust APIs and compile the selected calls

Status: Proposed

Scope: [Compiler and tooling](../README.md#compiler-and-tooling)

## Context

Can the compiler import a re-export named `digest`? What if rustdoc
shows a function that the production crate omits?

```sh
rg -n 'digest|phantom|format_version' docs/adr/0090_rust_support/0092-*.md
rg -n 'checksums|metadata' docs/adr/0090_rust_support/0091-*.md
```

Follow the local dependency name to its Cargo target, the re-export to
its definition and the generated call to rustc's diagnostic. An item
name alone cannot identify the enabled features or the import path.

## Decision

Use [Cargo's selected graph](0091-cargo-integration.md) to identify
libraries. Use [rustdoc JSON](https://doc.rust-lang.org/rustdoc/unstable-features.html#json)
to find candidate declarations. Require rustc to check every generated
call against the target build. The toolchain owns the bridge format.
Users import public Rust paths without maintaining a C header.

### Discovery

1. Apply the [build policy](0098-build-execution.md) before invoking
   rustdoc. Use a toolchain-supplied, pinned rustdoc and schema reader.
   Produce JSON for each referenced library target with the resolved
   features, edition, target and compiler configuration. Preserve the
   actual dependency edges. Running rustdoc on a dependency as an
   independent package with its defaults can describe a different API.
2. Read `format_version` first. Decode supported versions into typed
   records for modules, imports, items, parameters and bounds. Reject
   unsupported versions with the producer and supported versions.
   Treat rustdoc IDs as local to one document. Never persist one as
   a package, type or review identity.
3. Walk public paths from the library root. Follow explicit re-exports
   and resolve glob exports by namespace. Track visited edges. Respect
   visibility, retain the public spelling and report ambiguous paths.
   Map an external re-export to its exact dependency instance. Reject
   unresolved origins. A public re-export through a private module
   does not expose the private module itself.
4. Lower only imported items and the declarations needed to describe
   them. Unsupported unrelated items do not block an import. Reject
   a missing or unsupported requested item at its source use. Do not
   silently switch to another version or feature set.

A [docs.rs JSON file](https://docs.rs/about/rustdoc-json) can help a
reader explore a crate. It cannot certify a local target build. Cache
local discovery under the graph, tool versions, source digests and
configuration. A warm build must reach the same verdict as a clean one.

### Generation

For `use foreign rust::checksums::digest;`, retain the source span,
public path, resolved item, concrete signature, [trust mode](0090-foreign-interfaces.md)
and [conversion plan](0093-types-and-ownership.md). Give every generated
entry a private symbol derived from the bridge format version and the
complete binding identity. Check for collisions before linking.
Generate the Rust entry and C declaration from that one plan.

For a checksum the C declaration has the following shape. The short
name stands in for the generated symbol.

```c
uint32_t alu_digest(const uint8_t *data, size_t length);
```

In Rust, require a safe typed call. For this shape the [adapter](../0183-rust-checksum-proof.md)
checks `const _: fn(&[u8]) -> u32 = checksums::digest;` and calls
`checksums::digest(bytes)` directly. Keep pointer reconstruction in the bridge. Never call a
mangled Rust symbol from C. Reject a documentation-only path, changed
safety, unsatisfied bound or incompatible result at the import.
An item that type-checks still requires a matching behavioral contract.

`alunan check` must check the actual adapter with the selected Rust
compiler. Remap its errors to the Alunan import and concrete call.
Preserve the Rust error and generated source location for inspection.
Build the adapters together as one [static library](https://doc.rust-lang.org/reference/linkage.html)
for the first native backend. Collect native link requirements and
verify the final image for each target and profile. Report missing
runtime support without switching to Rust std. A successful source
check cannot certify that final link.

### Experiment on arm64 macOS

I used a temporary Rust 2021 library with `#![no_std]`, a wrapping
sum over bytes, `pub use hash as digest`, a second generic sum and
`#[cfg(doc)] pub fn phantom(_: &[u8]) -> u32 { 0 }`.

```sh
rustdoc +nightly-2026-11-25 --edition 2021 --crate-name checksums -Z unstable-options --output-format json lib.rs -o docs
```

JSON format 61 contained the re-export and `phantom`. Rustc 1.96.1
accepted the re-export and rejected `checksums::phantom` with E0425.
The probe deliberately used different toolchains to exercise the
separate discovery and compilation steps.

A C caller linked a Rust static library built with `panic=abort`.
The hosted bridge and the optimized core bridge returned 0 for an
empty input and 256 for bytes 1, 0, 255. The generic call also returned
256. The unoptimized core build failed to link `_rust_eh_personality`
even with dead stripping. The core bridge supplied a panic handler
that called C abort. This trial establishes neither freestanding
support nor a general guarantee about Rust runtime dependencies.

## Checks for the prototype

* Re-export one function twice. Preserve both diagnostic paths and
  one underlying definition. Reject a private path and a cyclic lookup.
* Disable a feature after discovery and repeat the check with the old
  cache. Reject the missing item before emitting an executable.
* Change the schema version, safety qualifier and result type separately.
  Diagnose each at its own stage. Test the final link in both profiles.

## Prototype evidence

The [reader](../../../src/adr_0092_binding_generation/discovery.rs)
accepts rustdoc JSON version 61 from `nightly-2026-11-25`. It follows
public paths, aliases and glob exports within one library. It rejects
unresolved external origins and checks the requested function for a
safe, synchronous Rust ABI. A function can take an [opaque owner](../0132-rust-owners.md)
by value or by reference, followed by an optional byte input. The byte
input can be a shared slice, a mutable slice or a [fixed array](0093-types-and-ownership.md#fixed-size-inputs).
Functions without an owner input can return an owner. All functions
can return a u32 or a [fixed byte array](0093-types-and-ownership.md#fixed-size-results).
Each result can be the success type of a Result with a [u32 error](../0128-rust-error-codes.md).
A foreign function can also return [`Option<u8>`](../0288-rust-optional-byte.md)
directly. The reader checks the enum's definition in `core`.
The module loader resolves the signature before checking the Alunan
arguments and the caller's result handling.

The [generator](../../../src/adr_0091_cargo_integration/bridge.rs)
compiles the typed Rust call before building the static library.
A documentation-only function appears in JSON and then fails with
E0425. The diagnostic includes the Alunan import, rustc error and
the directory containing the generated adapter. A successful
`alunan explain --host` reports the generated adapter and bridge.
The [package tests](../../../tests/packages/rust.rs) check that
identical invocations give the same report and that editing the
inspection copy cannot change the call.

The [C backend](../../../src/adr_0039_native_backend/mod.rs) uses
the checked symbol. It passes a pointer and a length for a slice.
For a fixed array the pointer alone suffices. Build
links the archive and [checks native imports](0098-build-execution.md#prototype-evidence)
before replacing the executable. Rust calls have no interpreter or
compile-time implementation.
