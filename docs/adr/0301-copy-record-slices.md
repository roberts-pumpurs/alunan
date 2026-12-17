# 0301. Fold a borrowed slice of Copy records

## What does the callback receive?

Why do two calls over the same three edges return 1233 and 1566?
Search the [index](../../examples/task-index/src/index.alu) and the
[caller](../../tests/packages/generic-fold/src/main.alu).

```sh
rg -n 'struct (Edge|Range) implements Copy' examples/task-index/src
rg -n 'fn (fold|digit|target|offset|limit)|fold\(|items\(\)|step\(' tests/packages/generic-fold
```

Both calls start at 1. Follow the last argument to see which digit
each step appends. `target` reads 2, 3 and 3. `offset` reads 5, 6 and 6.
The same [loop](../../tests/packages/generic-fold/fold/src/lib.alu)
uses `limit` to append 2 and 3 to the initial 4 for the ranges.
Searching for `Edge` or `Range` alone misses the loop. Follow the
`folds::fold` import and the first argument to find the element type.

## Decision

```alu
fn fold<T: Copy>(items: &[T], initial: usize, step: fn(usize, T) -> usize) -> usize {
    let mut acc = initial;
    let mut i = 0;
    while i < items.len() {
        acc = step(acc, items[i]);
        i += 1;
    }
    acc
}
```

Infer `T` from the borrowed record slice. Both records have two `usize`
fields, but a function that takes an `Edge` cannot process a `Range`.
Require the helper to declare `T: Copy`. The record must implement
`Copy` and contain no loans or resource owners. The guard proves that
the loop can read `items[i]`. The read copies one record. If the loop
binds that record to a local, passing the local by value requires an
explicit `copy` or `move`.

[`Sequence.items()`](0380-typed-sequences.md) lends the initialized
records. The caller keeps the sequence and the obligation to free it.
The loop needs no allocator. An empty slice returns `initial` without
calling `step`. Each subsequent call receives the previous result and
the next record in slice order, including repeated records.

The callback has no `needs` clause. A function that needs output authority
cannot supply this step, even if the caller has that authority.
This decision leaves captures, fallible steps and associated types open.

## Trace a call

```sh
rg -n 'enum Input|Input::Slice|Input::Callback' src/adr_0043_refinement_aliases/generics.rs
rg -n 'fn (abstract_body|generic_call|callback_argument)\(' src/adr_0036_compiler_architecture/lower
```

The compiler checks the helper before any call. It knows that indexing
the slice yields a copyable record. It cannot assume that record has a
`target` field. [Specialization](0300-ordinary-type-parameters.md) checks
the body again with each concrete record layout. This costs a separate
check for `Edge` and `Range`, but neither engine needs a runtime type test.

The two calls on `items` share a specialized body. Follow
`callback_argument` at each call to see which function supplies `step`.
The compiler checks the named function at the call site. Generated C
passes a function pointer through the existing callback interface.
This keeps one loop per record type. Reading the loop alone cannot tell
you whether it uses `target` or `offset`.

## Checks

```sh
cargo test --locked --test generic_fold
```

The [edit test](../../tests/generic_fold.rs) changes `target` to read
`edge.at`. The singleton now gives 15 instead of 12. Both engines must
return status 3 at that check even when the loop's arithmetic proof is
reusable. Removing the bound, reading at the slice length or passing
`limit` for edges must fail with the same diagnostic on a clean check.
Restoring the source must return status 0 again.
