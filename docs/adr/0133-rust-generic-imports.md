# 0133. Choose a Rust specialization at the import

Status: Accepted for the native prototype

## Question

Why can `pair` take two bytes and `triple` take three when they call the
same Rust function? Can a Rust trait bound make a borrowed slice live
longer than the call?

```sh
rg -n 'GENERIC_COMMAND|width::<|pair\(b|fn width|fn flip|fn sum<' tests/packages/rust.rs
rg -n 'specialization|Specialization::|fn same<F>' src/adr_009*
```

The [test program](../../tests/packages/rust.rs) names the choices in
its import.

```alunan
use foreign rust::checksums::{
    sum, alias::<Bytes>, flip::<&mut [u8]>,
    width::<2> as pair, width::<3> as triple,
};
```

A reader can find each array length by searching for the Alunan name.
The import leaves the argument to `sum` implicit. To see the chosen
type, follow the Rust declaration or run `alunan explain --host`.
The report spells out `sum::<Bytes>`. Inspect the generated Rust
source to see the lifetime that rustc checks.

## Decision

Resolve each imported name to one concrete signature before checking
Alunan calls. [ADR 0096](0090_rust_support/0096-generic-calls.md)
also proposes selection at a call. The prototype needs the signature
earlier to check the caller's loans and effects. Two specializations
in one module require two local names.

For a Rust function with one type parameter used directly as its only
input, select `Bytes` by default. An explicit `::<Bytes>` makes the
same choice. Only `::<&mut [u8]>` selects an exclusive loan. Each call
then requires a mutable argument. The compiler never retries a failed
trait bound with a stronger loan.

For `fn width<const N: usize>(_: [u8; N]) -> u32`, require a decimal
length on the import. Reuse the [fixed array check](0090_rust_support/0093-types-and-ownership.md#fixed-size-inputs)
at every call. The argument must have exactly that many bytes.
Rust receives a copy by value.

The [adapter](../../src/adr_0091_cargo_integration/bridge.rs) gives
each slice a lifetime chosen by the caller. For the shared sum the
function item must have this type inside the adapter.

```rust
fn invoke<'a>(bytes: &'a [u8]) -> u32 {
    let f: fn(&'a [u8]) -> u32 = checksums::sum::<&'a [u8]>;
    f(bytes)
}
```

Rust checks the trait obligations for every such lifetime. A bound
requiring `'static` fails. These calls still require the dependency's
foreign effect, Abort and Stall. The reviewed byte sum covers only its
original nongeneric declaration.

## Re-exports

Within one adapter, imports that select the same Rust build instance,
rustdoc item and argument share an exported entry. Rustdoc can see a
different re-export under `cfg(doc)`. For distinct paths the generator
passes both function items to a type check with one parameter `F`,
before either item converts to a function pointer. Different functions
with identical signatures fail this check. The check runs at compile
time. The host report retains both import sites.

## Checks and limits

Run `cargo test --locked --test packages rust_generic`. Five imports
produce four entries. The program sums a slice through two Alunan
helpers, reverses a mutable slice and calls both array lengths.
The negative cases include an invalid trait bound, a changed re-export
and a call with the wrong length.

Multiple generic parameters, result-only inference and generic owner
types remain open. The result must already have a supported concrete
representation.
