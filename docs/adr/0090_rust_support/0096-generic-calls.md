# 0096. Ask rustc to check concrete Rust specializations

Status: Proposed

Scope: [Compiler and tooling](../README.md#compiler-and-tooling)

## Context

Can an Alunan byte slice satisfy a Rust `AsRef<[u8]>` bound? If two
callers use the same Rust function with different types, can they
share a review?

```sh
rg -n 'generic|AsRef|E0277' docs/adr/0090_rust_support/0096-*.md
rg -n 'Foreign<D>|instance' docs/adr/0090_rust_support/0094-*.md
```

Follow the concrete input type to its Rust conversion and then inspect
the generated invocation. A search for the Rust function name misses
the selected trait implementation and its transitive behavior.

## Decision

Let Alunan select a concrete argument representation. Let rustc
resolve the Rust trait obligations for it. Never treat an Alunan trait
with matching method names as a Rust trait implementation.

Consider this illustrative public Rust declaration.

```rust
pub fn generic<T: AsRef<[u8]>>(src: T) -> u32
```

For an Alunan `Bytes` argument, select a borrowed Rust slice. Generate
a checked expression inside the [Rust adapter](0092-binding-generation.md).

```rust
let answer: u32 = checksums::generic::<&[u8]>(bytes);
```

The concrete argument shape is fixed. Each call still borrows for
its own lifetime. Rust may inline or specialize the implementation.
The generated C interface remains a concrete pointer, length and
integer result.

### Choosing arguments

1. Resolve one public function or inherent method by path. For a method
   identify the concrete receiver and required borrow or move. Reject
   ambiguity before choosing an effect contract.
2. Use the [canonical mappings](0093-types-and-ownership.md) to bind
   direct type parameters and parameters inside supported shapes.
   Repeated occurrences require the same Rust type. Infer a fixed array
   length only from an exact, statically known length. Never search
   for a type by trying conversions that copy, allocate or consume.
3. Permit explicit concrete arguments for otherwise undetermined types
   and integer constants. The provisional spelling `generic::<Bytes>`
   selects Rust `&[u8]`. Reject missing arguments when only a return
   type or trait constraint hints at the choice. Never invent a static
   lifetime to satisfy a bound.
4. Ask rustc to check the selected call, including trait bounds,
   associated types and visibility. Require an exact supported result
   conversion. Reject a result whose concrete identity or lifetime
   the adapter cannot express. Map the compiler diagnostic to the
   argument and retain the failing Rust obligation.
5. Check every non-type requirement under the resulting specialization.
   A valid Rust call can still require an unavailable provider or
   violate a caller's ownership or execution contract.

The first version supports concrete function calls. Reject an open
Alunan type parameter at a Rust call. Use an ordinary Alunan trait with a concrete implementation that calls
Rust. This preserves checking of unused generic bodies. Defer automatic
Rust trait implementations for Alunan types, trait objects and
unconstrained Rust extension method lookup.

### Identity and review

Key each adapter by the resolved definition and build instance,
canonical type and constant arguments, lifetime relationships,
conversion plan, target and boundary contract. Erase invocation-local
lifetime names after checking. Preserve which input can supply each
result. A public re-export can share code when these inputs agree.
Retain each caller's own source span.

Require an exact specialization in a reviewed record. Changing a type
argument can change which Rust code executes, including its destructor.
A review of a slice specialization cannot certify an owned input.
Check unreviewed calls under the same dependency marker and include
any additional conversion requirements. Generate adapters only for
requested specializations. A second identical request must not add
another exported entry.

## Experiment and checks

In the [checksum experiment](0092-binding-generation.md#experiment-on-arm64-macos),
rustc accepted the slice specialization and returned 256 for the
three input bytes. Replacing the type and value with `u32` and 0
produced E0277 because `u32` did not satisfy `AsRef<[u8]>`.

* Forward a byte slice through two Alunan helpers. Verify one concrete
  adapter and no allocation. Repeat through a public Rust re-export.
* Omit a result-only parameter and diagnose the missing choice.
  Supply a concrete type with an invalid bound and show the Rust cause.
* Change a constant length and a dependency feature independently.
  Invalidate stale adapters and reviews on both clean and warm builds.

## Prototype evidence

[ADR 0133](../0133-rust-generic-imports.md) fixes the choice at the
import. The [package tests](../../../tests/packages/rust.rs) pass
shared and exclusive byte loans through Rust trait bounds. They also
instantiate two array lengths. The compiler rejects a bound requiring
a static lifetime and two distinct functions that rustdoc reports as
aliases. Selection at individual call sites remains open.
