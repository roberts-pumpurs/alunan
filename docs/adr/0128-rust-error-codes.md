# 0128. Preserve Rust error codes and writes through mutable slices

Status: Accepted for the prototype

## Question

When the [hex decoder](../../examples/rust-hex/codec/src/lib.rs) sees
`FE0z`, what can Alunan read after the call fails?

```sh
rg -n 'decodeKey|RustError.Code|FE0z' examples/rust-hex/src
rg -n 'fn decode|fn digit|bytes\[pair' examples/rust-hex/codec/src
rg -n 'enum RustError|ResultU32|write_entry' src
```

The [caller](../../examples/rust-hex/src/main.alu) gets
`RustError.Code(3u32)` and reads the first decoded byte, 254.
The error type preserves all 32 bits. To learn that 3 means the input
offset and which bytes changed, follow the import to the Rust body.
The same code from another function can mean something else.

## Decision

Map Rust's `core::result::Result<u32, u32>` to
`Result<u32, RustError>`. The [core declaration](../../src/library/rust.alu)
has one variant, `Code(u32)`. Import `core::rust::RustError` to name
or unpack it. An exhaustive match may also use `Err(_)`. The type
carries no authority. The caller still declares the resolved
[foreign effect](0090_rust_support/0090-foreign-interfaces.md#unreviewed-execution),
Abort and Stall.

Keep every code, including zero and the maximum u32. A success with
the same number must take a different arm. Propagating the result
with `?` preserves the code. A Rust panic terminates the process.

The [reader](../../src/adr_0092_binding_generation/discovery.rs)
checks the resolved type path and the two type arguments. The
[adapter](../../src/adr_0091_cargo_integration/bridge.rs) assigns the
actual item to a typed Rust function pointer. These checks reject a
local enum named Result, a widened code or a retained slice.

Accept one shared or exclusive byte slice. The
[loan checker](../../src/adr_0060_loan_analysis.rs) tracks access until
the call returns. An exclusive call may change any byte it borrows
on either outcome. It preserves the length. A disjoint live view
remains usable. A shared view overlapping the exclusive range cannot
cross the call. For an empty loan the adapter constructs an empty Rust
slice of the required mutability.

## Native boundary

Use the [tag and output slots](0090_rust_support/0095-failure-and-cleanup.md#a-result-has-one-active-payload)
for both loan kinds. The Rust adapter writes the success slot and
returns 0 or writes the error slot and returns 1. The
[C caller](../../src/adr_0039_native_backend/mod.rs) selects one slot
after checking the tag. An invalid tag aborts before either read.
Ordinary u32 results keep the direct return convention.

Run `cargo test --locked --test packages rust::`. The
[tests](../../tests/packages/rust.rs) exercise both paths, an empty
slice, overlapping and disjoint loans, and changed signatures under
the same lock. They also require the checker to diagnose an invalid
index inside the error arm.
