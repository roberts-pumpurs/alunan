# 0216. Track two allocator parameters on an owned record

Accepted for [explicit cleanup](0014-explicit-cleanup.md),
[typed remainders](0021-typed-remainders.md) and
[allocator identity](0027-allocator-identity.md).

## Question

Why can `first.reset()` run before the program prints `label`?

```sh
rg -n 'Parcel|pack\(|send\(|move parcel|move pending|free\(|reset\(' tests/programs/record-arenas.alu
```

In [the example](../../tests/programs/record-arenas.alu), `pack` returns
`Parcel<X, Y>`. Follow the arguments at the call. The first arena supplies
`X` for `data`. The second supplies `Y` for `label`. The order of the
initializers and the order of the helper's generic parameters both differ
from the field order.

In `send`, the split transfers `data` to a local binding. Its deferred
release runs before the first arena closes. The return type still spells
`Parcel<X, Y> without { data }`. To find which allocator the caller must
keep alive, read the fields left after the selection. Only `label` remains.
The caller frees it with `right` before resetting the second arena.

## Decision

Bind each owner to the allocator parameter on its field declaration.
A helper taking `Parcel<X, X>` requires both fields to use the same
allocator. Separate parameters allow the caller to choose the same
allocator or different ones. Each field still requires a separate owner.

```sh
rg -n 'record_brands|fn instantiate|fn substitute' src/adr_0027_allocator_identity.rs
rg -n 'fn construct|fn field_value|fn split_record' src/adr_0036_compiler_architecture/lower/records.rs
rg -n 'fn select|source.brands' src/adr_0021_typed_remainders.rs
```

The checker keeps the arguments in declaration order. It drops a slot
when the last field that uses it leaves the record. A borrowed receiver
can hide the allocator names. In that case, two fields must share both
the receiver and the declared slot before a swap or a conditional borrow
can treat their allocators as equal. Generated records still contain just
the source fields. Neither engine compares allocator identities.

## Limits

A record with two allocator parameters has two direct `Buffer` or
`String` owners, one per parameter. It can also hold scalar fields.
It cannot contain a view, a nested record or a file. A nested owner and
its siblings still share one allocator. A positional pair also requires
one allocator.

A record with both slots live cannot be a `Result` payload, a callback
input or output, or a single-parameter type alias. Inherent methods
can hide the identities. Use an ordinary helper to name both.
A remainder with one live slot can use a single-parameter alias.

To release both fields together, [schedule a helper](0287-deferred-record-release.md)
that consumes and splits the record. To keep one field beyond the first arena
reset, split the record first and schedule each release in its own scope
as in `send` and `main` above.

## Check

Run `cargo test --locked --bin alunan --test native_grep --test incremental record_arenas`.
The interpreter and native code request four bytes and five bytes.
Shorten either arena by one byte or shorten both. Each failed request
leaves an empty field. The native test checks the block and the arena
on each release and checks for live blocks at both resets.
Reordering the parameters and their arguments produces identical C.
Reordering only the parameters fails both clean and cached checks.
