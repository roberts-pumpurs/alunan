# 0300. Specialize records and functions at compile time

## Question

Why does one call to `value` return 42 and another return `false`?
Search the [caller](../../tests/packages/generic-types/src/main.alu)
and the modules it imports.

```sh
rg -n 'struct Hit<|fn value<|Hit<|value\(move' tests/packages/generic-types/src
```

In `main`, `a` holds 42 in a `Hit<usize>`. In
[`enabled`](../../tests/packages/generic-types/src/flags.alu),
`b` holds `false` in a `Hit<Bool>`. Both callers import
[the same accessor](../../tests/packages/generic-types/src/hits.alu).

The record declaration uses `T` for the type of its `value` field.
The accessor declares its own `T`. It matches `Hit<T>` against the
argument and returns that same `T`. Searching for `usize` alone misses
the accessor. Follow the import and the argument binding to find
which type the call returns.

## Decision

An ordinary type parameter stands for a value type. Infer it from
constructor fields or call arguments. An expected type can supply
context, as in `let a: Hit<usize> = Hit { line: 1, value: 42 };`.
Every occurrence of one parameter must agree. A function that takes
two `Hit<T>` arguments cannot accept one of each kind.

Identify a record by its declaration and its ordered type arguments.
A renamed import still denotes the original record. Two modules can
declare records with identical names and fields without making them
interchangeable.

[Check every helper](0070-core-by-default.md#dependencies-and-final-size)
with a distinct abstract type for each parameter. Even without a call,
`fn bad<T, U>(x: T, y: U) -> U { x }` fails. Check each concrete
substitution too. The concrete field types determine whether the body
can copy a value or must move it.

```sh
rg -n 'enum Pattern|fn (infer|substitute|instantiate)' src/adr_0043_refinement_aliases/generics.rs
rg -n 'fn (abstract_body|generic_call|construct|project|split_record)\(' src/adr_0036_compiler_architecture/lower
rg -n 'record.fields.iter|ty\(field.ty\)' src/adr_0039_native_backend/mod.rs
```

Both engines use the concrete fields in declaration order. The native
backend emits `size_t` for the first payload and `_Bool` for the second.
Specialization can increase compile time and code size. Calls with the
same input types reuse a body. Sharing one body across layouts would
require a runtime type descriptor or a common representation. The
chosen layout lets native code read the field at a fixed offset.

## Ownership and limits

The call `value(move a)` consumes the record. Writing `value(copy a)`
requires `Hit` to implement `Copy`. The compiler checks the fixed fields
at declaration and the substituted fields at each use.

Ordinary arguments support scalars, fieldless enums and records without
loans or resource owners. Reading `hit.value` cannot implicitly copy a
nested record. To transfer a record payload, split the enclosing record
and move the binding. See `take` in the
[ownership test](../../tests/generic_types.rs).

The `A` in `Buffer<A>` identifies the allocator that must free the
buffer. The parameters in `AppendFile<S, G>` identify a policy and a
grant. A lifetime names the source of a loan. None supplies a field
layout. Keep these parameters in separate declarations for now.
See [record allocators](0216-record-allocators.md) and
[record grants](0283-record-grants.md).

Ordinary generic helpers take value arguments. Each type parameter
must occur in an input. Bounds, callbacks, raising helpers and recursion
that changes type arguments remain outside this decision.
[ADR 0301](0301-copy-record-slices.md) adds a `Copy` bound for record
slices and named pure callbacks.

## Checks

```sh
cargo test --locked --test generic_types
cargo test --locked --test packages a_reexport_keeps
```

Compare interpreter output and native output. Edit the flag module
to use the numeric specialization, restore the flag and change the
accessor to return `hit.line`. The flag call now fails. Repair the
accessor. Cached and clean runs must agree after each edit.
