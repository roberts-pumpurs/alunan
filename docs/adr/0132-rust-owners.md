# 0132. Check who releases a Rust owner

Status: Accepted for the native prototype

## Question

If the second call to `start` fails in `preview`, who destroys the
first checksum? Can the caller retry `finish` after an error?

```sh
rg -n 'fn preview|start\(|release\(|finish\(move|drops\(' examples/rust-owner/src
rg -n 'type Running|impl Drop|fn start|fn finish' examples/rust-owner/digest/src
```

The [caller](../../examples/rust-owner/src/main.alu) reserves the first
checksum for release before it attempts the second call. The second
`?` runs that release on error. In `sum`, the caller moves the checksum
into [finish](../../examples/rust-owner/digest/src/lib.rs). Rust takes
it even when the result is `Err(2)`. A retry needs a new checksum.

A search for `release` alone misses the move. To find the destructor
behind both paths, follow the constructor's return type to its Rust
`Drop` implementation. Run `alunan explain --host --locked` in the
example to see the resolved type, effects and generated Rust source.

## Decision

Give the checker an opaque owner type for each resolved Rust build
instance and struct path. Follow local type aliases. The Rust alias
`Running` and its target `Checksum` accept the same owner. A second
version of the crate has its own type, even with identical fields.

A constructor returns a value or `Result<T, u32>`. The generated
[Rust adapter](../../src/adr_0091_cargo_integration/bridge.rs) checks
`T: Unpin + 'static` and boxes each successful value. An error publishes
only its code. Alunan checks the result tag before reading either slot.
The handle has no source operation for inspecting the address or fields.

| Alunan operation | Rust operation | What the caller keeps |
| --- | --- | --- |
| `current(&state)` | Lend `&T` for the call. | The owner. |
| `update(&mut state, tail)` | Lend `&mut T` from a mutable binding. | The owner with any mutations, even on error. |
| `finish(move state)` | Recover the box and pass its contents by value. | Only the result. Rust owns the moved value. |
| `state.release()` | Recover and drop the box in Rust. | No owner or fallible result. |
| `defer state.release()` | Reserve the release for ordinary scope exit. | Permission to borrow until exit. |

The [ownership check](../../src/adr_0014_explicit_cleanup.rs) follows
each branch. It rejects copies, discarded success payloads, use after
transfer and any ordinary exit with a live owner. The compiler emits
cleanup on the exit paths. It needs no runtime flag to detect a second
release. An abort carries no cleanup guarantee. Rust controls what
happens to a value after a consuming call.

## Allocation and effects

The [root manifest](../../examples/rust-owner/alunan.toml) selects
the [system allocator](0130-rust-system-allocator.md) and permits
`runtime = "alloc"` on the dependency. The adapter needs a box even
when the crate itself uses only core. Allocation failure aborts.

Construction needs `Alloc<rust::system>`. Consumption and release need
`Free<rust::system>`. An Alunan arena cannot satisfy either permission.
Every unreviewed call, including deferred destruction, also requires
`Foreign<rust::digest>`, `Abort` and `Stall` for this crate.

## Limits and checks

The prototype infers local owner types for public, nongeneric structs
in the selected crate. A free function can take one owner first and
an optional byte input. A function taking an owner cannot also return
one. Alunan signatures cannot yet name these types. Generic owners,
pinned values and borrowed results need separate rules.

Run `cargo test --locked rust_owner`. The [package tests](../../tests/packages/rust.rs)
check invalid transfers, missing permissions, incompatible versions and
a pinned field. The [linked test](../../src/adr_0091_cargo_integration/tests.rs)
counts six successful allocations and checks each address at release.
The example independently counts six destructor calls.
