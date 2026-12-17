# 0021. Derive field sets with `only` and `without`

Status: Accepted

## Context

After grep hands off the input file, who owns the buffer? Search for
`move state` and follow the binding after `..`. The pattern names the
extracted fields. To list everything the other binding owns, read the
original struct declaration.

## Decision

Use `only` to select fields and `without` to remove fields from a type.
Check the names against the input type at compile time. The selected
fields keep their declared types.

```text
struct SearchState {
    file: File,
    buffer: Buffer,
    pattern: String,
    count: Int,
}

type Progress = SearchState without { file }
type Statistics = SearchState only { count }
```

`Progress` owns the buffer and pattern and contains the count. It has
no `file` field. `Statistics` contains just the count. If we add a field
to `SearchState`, it becomes part of `Progress` automatically. Use
`only` when adding a field should require a deliberate edit to the alias.

These operators describe types. They perform no work on a value. Passing
an owned `SearchState` to a function taking `Statistics` would lose the
other fields. Reject that implicit conversion.

## Split an owner

When the input identifies the struct, the pattern can omit its name.
Use `..` to bind all remaining fields to a new owner.

```text
fn split(state: SearchState) -> (File, Progress) {
    let { file, ..rest } = move state
    (move file, move rest)
}
```

The [move](0013-moves-and-copies.md) consumes `state` completely.
`file` has type `File` and `rest` has type `SearchState without { file }`.
Each owner must [release or transfer](0014-explicit-cleanup.md) its
resources.

A remainder can itself be split. After these two lines, `remaining`
has type `SearchState without { file, buffer }`.

```text
let { file, ..rest } = move state
let { buffer, ..remaining } = move rest
```

Reject `let file = move state.file` when it would leave `state` partially
usable. An explicit split gives the reader a new name to follow.
Searching for `SearchState` alone misses unnamed patterns, so follow
the input binding back to its parameter or producer.

## Checks for the prototype

1. Accept returning `rest` as `Progress`. Reject passing it to a function
   that requires a complete `SearchState`. Identify the missing `file`.
2. Reject `state.count` after the split. Accept `rest.count` and reject
   `rest.file`. Reject extracting `file` a second time.
3. Add an owned field to `SearchState`. Require the owner of `rest` to
   release or transfer it. Check that `Statistics` still contains only
   `count`.
4. Reject `SearchState only { coutn }` and `SearchState without { coutn }`
   at the misspelled field.

The [research](../research/partial-moves.md) compares alternatives.
[ADR 0022](0022-receiver-fields.md) defines which methods a remainder
can call and which fields those methods borrow.

## Compiler checks

Run `cargo test --locked typed_remainders`. In the [search example](../../tests/programs/typed-remainders.alu),
follow `move state` through `close` and `move progress` through `report`.
The last field still has type `Positive`, so `hits` can subtract one.
The compiler also accepts extracting both fields in the opposite order.
A [second extraction of file](../../tests/programs/remainder-removed.alu)
fails at the field name.

The compiler identifies a remainder by its original struct and the
surviving fields in declaration order. A type alias, a function parameter
and a generic effect can spell that set differently. Another struct with
the same fields still has a different identity. A remainder keeps the
original struct's explicit `Copy` permission. A split must bind every
field, either by name or through `..rest`.

The [view example](../../tests/programs/remainder-views.alu) splits off
one view and writes to its source while the other view stays live.
Switching the write to the second source fails. Extracting the last field
can leave an empty remainder. It can pass to a function and split as
`let {} = move empty`. Direct empty constructors are unsupported.

In the [owning example](../../tests/programs/owned-remainder.alu),
`type Pending<A> = State<A> without { data }` keeps the label and its
allocator identity. After extracting the label, `State only { count }`
needs no allocator. Adding another owner to `State` makes the second
remainder too large for that return type. Extracting the new owner
fixes the type, and [the cleanup check](0014-explicit-cleanup.md#owning-struct-fields)
requires a release or transfer. Run `cargo test --locked owned_remainder`.

[ADR 0216](0216-record-allocators.md) shows when a split lets one
arena reset while the remainder still owns storage in another arena.

## Nested structs

Does a split let the caller reuse the input array? In the
[packet example](../../tests/programs/nested-struct.alu), follow
`move packet`, `move rest` and `move last`. The last split yields a
`Header`. Its `Label` still holds the view of `input` and the proof
that `count` is positive. Both copies of the header borrow the array.
[Writing before the last read](../../tests/programs/nested-struct-stale.alu)
fails. The checker tracks the outer field that carries a view. Extracting
a nested struct conservatively keeps all views stored inside that field.

A split transfers a nested struct as a unit. Reading `packet.stamp` as
a value would silently duplicate a move-only stamp. Reading through
`&packet.stamp` and `.*` has the same restriction. To keep the original
packet, every nested type must opt into `Copy` before the packet can
[declare it](../../tests/programs/nested-struct-copy.alu). Then split an
explicit copy. Run `cargo test --locked nested_struct`.
