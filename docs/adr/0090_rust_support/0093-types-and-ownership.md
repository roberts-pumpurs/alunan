# 0093. Lend bytes and keep Rust owners opaque

Status: Proposed

Scope: [Language guarantees](../README.md#language-guarantees)

## Context

Can a checksum borrow an empty slice? Who destroys a Rust object if
a later operation fails?

```sh
rg -n 'alu_digest|length' docs/adr/0090_rust_support/0092-*.md
rg -n 'Hasher|release|empty' docs/adr/0090_rust_support/0093-*.md
```

Follow each parameter to the conversion table and the owner's last
move to its release. A reader must inspect the generated adapter to
see which Rust allocator owns the storage.

## Decision

Give the boundary a small set of explicit conversions. Start with
the checksum in [ADR 0090](0090-foreign-interfaces.md). Add each
remaining shape only after its checks pass on the selected target.
Reject unknown layouts. A matching size alone cannot establish
validity, alignment, aliasing or ownership.

| Rust shape | Boundary representation | Required behavior |
| --- | --- | --- |
| `()`, `u8`, `u32`, `u64` | Void or exact-width unsigned integer | Check target width and calling convention. |
| `usize` | Target size type | Require matching width and range on both sides. |
| `bool` | One byte | Encode false as 0 and true as 1. Reject any other value before constructing a Boolean. |
| `&[u8]`, `&mut [u8]` | Pointer and byte count | Borrow shared or exclusive storage for the call. |
| `&str` | Shared UTF-8 bytes and length | Accept validated Text. Require explicit validation for raw bytes. |
| `[u8; N]` by value | Caller storage of exactly N bytes | Copy by value. For a result, initialize the entire destination on success. |
| `Option<T>`, `Result<T,E>` | Explicit tag and separate payload slots | Use the [outcome protocol](0095-failure-and-cleanup.md). Map each payload independently. |
| Rust struct, String, Vec or other owning value | Opaque Rust owner | Preserve type identity and run the matching Rust release operation. |

The initial table excludes raw pointer imports, packed fields, borrowed
results, trait objects, arbitrary tuples and direct aggregate layout
sharing. A reviewed wrapper can expose supported shapes instead. An
Alunan `Buffer` cannot adopt a Rust Vec allocation under a different
allocator. Copy explicitly into caller storage when ownership must change.

### Slice loans

The caller establishes initialized storage in one live allocation,
length within `isize::MAX`, alignment and a range that cannot wrap.
Use the borrow and [range proofs](../0055-disjoint-borrows.md) before
the call. Guard any remaining dynamic precondition explicitly or
reject the binding. For a zero length, construct an empty Rust slice
without dereferencing or passing a null pointer to
[Rust slice construction](https://doc.rust-lang.org/stable/core/slice/fn.from_raw_parts.html).
For a nonempty input, lend the original address. Keep the allocation
stable until the last foreign access.

Prevent writes through aliases of shared bytes and all conflicting
access to mutable bytes. A mutable argument can have changed on a
returned error. Discard invalidated refinements on both outcomes.
A safe Rust signature must accept the short loan. Reject a requirement
for static storage, retained access or asynchronous completion.
Apply the same checks to callback and handler captures.

### Opaque ownership

Distinguish owners by resolved Rust type, concrete arguments and
compatible build instance. Two identical names in different crate
versions cannot exchange handles. A public alias of the same type can.
Keep handles private to generated code. Deny copying, arithmetic,
construction from integers and implicit thread transfer.

Use a Rust-owned box for the first sized, movable owner representation.
Rust allocates it before publishing the handle. Only its matching
adapter may reconstruct the box under the [Rust ownership rules](https://doc.rust-lang.org/std/boxed/struct.Box.html#method.from_raw).
Account for boxing even when the underlying type allocates nothing.
Require an allocation-capable runtime and the
[allocator contract](0094-foreign-effects.md). Exclude pinned and
self-referential representations from this first mapping.

| Operation on an illustrative Hasher | Alunan obligation |
| --- | --- |
| Construct | Success creates one owner. Failure publishes none. |
| Inspect through `&self` | Borrow shared. Internal Rust mutation still needs its behavioral contract. |
| Update through `&mut self` | Borrow exclusively and restore access after return. |
| Finish by value | Consume once on entry to Rust, including when it returns an error. |
| Release | Consume the live handle and run Rust destruction once. |

A failed consuming operation can return an owner explicitly in its
error payload. Track the returned owner separately. Never revive
the moved input automatically. Apply [mandatory cleanup](../0014-explicit-cleanup.md)
to every returning path. A scheduled release reserves the final move.
Reject a later consuming finish that would leave a second release.
The adapter must identify release and its effects before exposing
a constructor.

## Checks for the prototype

1. Compare the original and observed addresses for nonempty input.
   Exercise zero length, embedded zeros and lengths beyond the admitted
   range. No invalid input reaches Rust.
2. Reject a mutable slice overlapping a live shared argument. Allow
   adjacent disjoint slices. Mutate then return an error and recheck
   any predicate that depended on the old bytes.
3. Count allocations and drops through construction failure, early
   return, explicit release and consuming finish. Require exactly one
   destruction per acquired owner. Reject a second move.
4. Reject a handle from another crate version and a constructor with
   no usable release. Reject boxing in a core-only image.

## Prototype evidence

Run `cargo test --locked --test packages rust_sees_the_same_byte`.
The [test](../../../tests/packages/rust.rs) lends bytes 1 through 3 of
a local array to Rust. Rust records the address of the second byte
as an integer. Alunan changes that byte and lends bytes 2 through 4.
Rust checks that the first byte of this slice has the recorded address
and returns its new value. The [checksum commands](../../../examples/rust-checksum/README.md)
also pass an empty slice. The [hex decoder](../../../examples/rust-hex/README.md)
borrows a mutable subrange. The tests keep a disjoint view alive and
reject an overlapping view used after either return path. Both loan
kinds end at return.

The [checksum owner](../../../examples/rust-owner/README.md) lives
across calls. [ADR 0132](../0132-rust-owners.md) covers local structs,
aliases and the generated release. Returning an owner in an error
payload remains open.

### Fixed-size inputs

Does reversing the bytes in Rust change the Alunan caller's buffer?

```sh
rg -n 'rust_array_arguments|fn readWord|fn word|bytes.reverse' tests/packages/rust.rs
rg -n 'ByteInput::Array' src
```

The [test](../../../tests/packages/rust.rs) passes four bytes starting
at offset one. Rust reverses its copy before reading a big-endian word.
Alunan reads the same view again and sees the original bytes.

For a Rust parameter `[u8; 4]`, `alunan explain --host` shows
`{ b: Bytes | b.len() == 4 }`. The [checker](../../../src/adr_0036_compiler_architecture/lower/rust.rs)
requires an exact length proof at the call. A guard that excludes
short inputs alone still allows five bytes, so it fails. Changing the
Rust length to three invalidates the call under the same lock.

The [bridge](../../../src/adr_0091_cargo_integration/bridge.rs)
copies the array through a pointer with byte alignment. It receives
no runtime count. At length zero it constructs `[]` without reading
the pointer. A reader must follow the generated adapter to distinguish
a by-value copy from a borrowed slice with the same length refinement.

The reader accepts decimal lengths in rustdoc. The generated Rust
function pointer checks the complete type against the compiled item.
A [generic import](../0133-rust-generic-imports.md) can also supply
a decimal value for a single const length parameter. Run
`cargo test --locked --test packages rust_array_arguments`.

### Fixed-size results

If Rust changes its input and then fails, which bytes can Alunan read?

```sh
rg -n 'rust_array_results|fn pair|match pair|takeFirst' tests/packages/rust.rs
rg -n 'prove_rust_length|RustPayload::Array' src/adr_0036_compiler_architecture/lower.rs
rg -n 'ok.cast|err.write' src/adr_0091_cargo_integration/bridge.rs
```

The [test](../../../tests/packages/rust.rs) calls
`pair(&mut buf[0..2], &mut buf[2..4])`. Rust takes only the first
slice. It increments byte 0 and returns `Err(17)` on the first call.
Alunan sees the increment and the original bytes at offsets 2 and 3.
On the second call Rust succeeds. Both destination bytes now match
the updated input.

A Rust return type of `[u8; N]` adds a final Alunan argument
`{ out: &mut [u8] | out.len() == N }` and returns Unit. For
`Result<[u8; N], u32>`, the Alunan result is `Result<Unit, RustError>`.
Read `alunan explain --host` to see the caller's signature. Follow the
Rust declaration to distinguish the destination from an input that
Rust can change on either path.

The checker requires an exact length proof. Both loans remain live
through the call. Adjacent ranges work. Overlapping ranges fail even
when Rust takes its input by value. The adapter writes all N bytes
on success and leaves the destination alone on error. At length zero
it still calls Rust and never accesses the destination pointer. The
caller supplies the storage. The conversion needs no allocator.

Run `cargo test --locked --test packages rust_array_results`.
