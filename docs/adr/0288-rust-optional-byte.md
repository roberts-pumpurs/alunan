# 0288. Import a Rust function that returns an optional byte

Accepted for [Rust failure and cleanup](0090_rust_support/0095-failure-and-cleanup.md).

## Question

Can the [caller](../../tests/packages/rust.rs) distinguish an empty
slice from one that starts with 0 or 255?

```sh
rg -n 'rust_option_u8|pub fn first\(b:|let saved = first|move saved' tests/packages/rust.rs
rg -n 'OptionU8|NO_BYTE' src
```

Yes. The signature tells you which type the function returns. To find
out when it returns `None`, follow the import to the Rust body.
`b.first().copied()` returns `None` only for an empty slice.
The caller borrows `saved` with `if let Some(byte) = &saved`, then consumes
it with `let Some(value) = move saved else { ... };`. Both patterns
see the same byte, including 0 and 255.

## Decision

Accept a direct return of `core::option::Option<u8>` on a supported
foreign function. The [binding reader](../../src/adr_0092_binding_generation/discovery.rs)
checks the enum's crate and path in rustdoc. Its only type argument
must be the primitive `u8`. The [adapter](../../src/adr_0091_cargo_integration/bridge.rs)
checks the compiled function against a Rust function pointer type.
This catches a different signature under `cfg(doc)`.

Rust matches the enum before crossing the native boundary. It returns
tag 0 for `None` and leaves the output byte untouched. For `Some` it
writes the byte and returns tag 1. The [native caller](../../src/adr_0039_native_backend/mod.rs)
reads the byte only for tag 1. It maps tag 0 to 256, the value Alunan
uses for `None` in a 16-bit slot. It aborts on any other tag.
Neither side needs to know the layout of a Rust enum.

For this import, `alunan explain --host` reports
`fn(Bytes) -> Option<u8> needs Foreign<rust::hex>, Abort, Stall` and
`Rust core runtime`. The byte needs no allocator. The call still has
ambient process authority. The [reviewed checksum contract](../../src/adr_0091_cargo_integration/bridge/admission.rs)
admits no optional return. Other optional payloads, nested options
and option arguments remain unsupported.

## Checks

Run `cargo test --locked --offline --bin alunan --test packages rust_option_u8`.
The [linked test](../../src/adr_0091_cargo_integration/tests.rs) checks
all 256 bytes, an untouched slot on empty input and a forged tag of 2.
The package tests exercise both patterns and reject missing effects,
a local enum named `Option` and a changed return type.
