# 0080. Give each callback invocation a fresh borrow

Status: Proposed

Scope: [Language guarantees](README.md#language-guarantees)

## Context

Can a visitor save a mutable view from its first call and use it while
the second call edits the same bytes? Can it keep the first count?

```sh
rg -n 'visitTwice|countBytes|remember|Slot' docs/adr/0080-callback-lifetimes.md
rg -n 'work: fn|release\(move owner\)' docs/adr/0015-chained-cleanup.md
rg -n 'withLine|onOverrun|takeOverrun' docs/adr/0078-interrupts-and-concurrency.md
```

Follow the callback parameter to see who chooses the lifetime of the
view. Then follow the result type and any state the callback can write.
A search for `return` misses an escape through a field assignment.
The signature should settle whether the visitor can reuse the buffer
even when the callback body lives in another package.

## Decision

Bind a lifetime inside a callback type when the function invoking the
callback must be free to choose a fresh borrow on each call. The
callback must work for every valid choice of that lifetime. The caller
can choose a result type outside that binding. Such a result cannot
depend on the fresh borrow.

Use ordinary [input lifetime rules](0024-permission-aliases.md) for
the short form. In a function type, each unnamed input borrow gets
an independent lifetime bound by that function type. An explicit
lifetime declared further out keeps its outer meaning. The following
examples use provisional syntax.

### Two visits to one buffer

```text
fn visitTwice<S, R, E>(
    state: &mut S,
    bytes: &mut [u8],
    visit: fn(&mut S, &mut [u8]) -> R needs E
) -> (R, R) needs E {
    let first = visit(state, bytes);
    let second = visit(state, bytes);
    (move first, move second)
}

fn countBytes(last: &mut usize, view: &mut [u8]) -> usize {
    *last = view.len();
    view.len()
}
```

The two calls reborrow the arguments. The outer function holds both
exclusive loans for the duration of `visitTwice`. During a call it
must respect the shorter loans it gave to `visit`. After the call
it can lend both arguments again even while `first` remains live.
Passing `countBytes` fixes `S` and `R` to `usize` and
`E` to the empty set.

Expand the callback type as follows.

```text
fn<'s, 'v>(&'s mut S, &'v mut [u8]) -> R needs E
```

The outer call fixes `S`, `R` and `E` once. The inner binder introduces
`'s` and `'v` independently on each invocation. Repeating a name inside
one binder expresses a shared lifetime constraint for that call.
The binder says nothing about call count. A callback used twice must
also remain callable after the first call. Reject consuming an owner
on the first call if the second call still needs it.

### Why storing the view fails

```text
struct Slot<'saved> {
    previous: Option<&'saved mut [u8]>
}

fn remember<'saved>(slot: &mut Slot<'saved>, view: &'saved mut [u8]) {
    slot.previous = Some(view);
}
```

The relationship in `remember` permits storage when a direct caller
supplies a sufficiently long loan. Passing it to `visitTwice` would
require every fresh `'v` to last as long as the lifetime inside the
already chosen `Slot`. Reject that substitution at the callback
argument. If a callback instead declares an independent lifetime for
`view` and attempts the same store, reject the assignment in its body.

```text
remember cannot be used as visit
  visit lends view for one invocation
  Slot.previous requires the outer lifetime 'saved
  the next call can borrow the same bytes again
```

Show the binding site, the conflicting dependency and the destination
when known. A caller can keep an owned summary or copy bytes into
independent storage. Copying a reference into an owned struct preserves
its lifetime dependency.

### Results that carry references

| Callback contract | What the invoker can keep |
| --- | --- |
| `fn(&mut [u8]) -> usize` | An owned count across visits |
| `fn(&mut [u8]) -> R` with outer `R` | Any fixed result independent of the fresh loan, including a reference to unrelated longer-lived data |
| `fn<'v>(&'v [u8]) -> &'v [u8]` | A view that keeps the source borrowed through its last use |
| `fn(&'outer [u8]) -> Unit` with outer `'outer` | The callback can retain the input for the declared outer lifetime. The invoker must supply that loan. |

A fresh input alone does not guarantee a nonescaping borrow. In the
third row the result explicitly carries the lifetime. The same rule
applies to an elided borrowed result with one unambiguous input.
An invoker can inspect that result locally. Reject an overlapping
mutable borrow while the result remains live. To return a view to the
outer caller, declare its dependency on an outer input and prove that
the actual loan lasts long enough.

Apply the fixed-result rule to every variant of `Result` and `Option`,
stored references, nested callables and effect arguments. In particular
`Err(view)` cannot carry a visit loan in an outer error type.
A callback can lend a view to a helper or a handler that finishes with
it in time. Reject exporting the loan through a longer-lived handler
capture or pending operation.

### The callback value has its own lifetime

Keep the lifetime of a callable separate from those of its arguments.
A named function with no captures can remain available after the visit.
A callable borrowing a local can be retained only while that loan
allows it. To lend the callable itself for a scope, take an ordinary
borrow of it and exclude that loan from the result and longer-lived
state. The inner lifetime binder alone cannot prevent registration
of a callable for later use.

The first examples use named functions and explicit state. Apply the
same escape checks to captured state wherever the language supports
it. This decision leaves closure capture syntax and callable ownership
modes open.

### Checking and execution

1. Resolve lifetime names by binder. Check a supplied callback against
   fresh, arbitrary lifetime names for the required inner borrows.
   Keep outer types and lifetimes fixed. Reject any constraint that
   makes a fresh lifetime outlive an independent outer lifetime.
2. At each invocation, create the actual reborrows in
   [loan analysis](0060-loan-analysis.md). Track derived references
   through calls, fields, branches, loop edges and every exit. A
   temporary stored and consumed within the call is valid. No loan
   may survive beyond the lifetime its signature permits.
3. Check [effects](0079-trait-method-effects.md) and
   [cleanup](0014-explicit-cleanup.md) independently. A callback with
   an empty effect set can still attempt an invalid store. A callback
   that returns an owned error can still leave cleanup obligations.
4. Keep a loan live across [suspension](0005-suspension.md) if resumed
   work can use it. A suspended invocation has not returned. Require
   proof of valid storage and exclusion through completion or
   cancellation before allowing reuse.

Apply the same checks in `alunan check`, build and run. Erase lifetime
binders after checking. Repeated calls need no generation counter,
runtime borrow flag or implicit copy of the input.

### Library applications

In [using](0015-chained-cleanup.md), `work: fn(&mut T) -> R` permits
release after a normal return because `R` cannot retain the temporary
loan. The release still needs a valid path on each allowed exit.

In [withLine](0078-interrupts-and-concurrency.md), the provider retains
the outer loans until teardown. Each handler invocation receives fresh
loans. The foreground can keep the Boolean returned by `takeOverrun`.
It cannot keep a reference into the window's state. The provider must
still prevent overlapping entry and stop delivery before releasing
storage. No lifetime binder proves that a callback cannot block.

## Checks for the prototype

I checked seven equivalent cases with Rust 1.96.1 using
`for<'s, 'v> FnMut(&'s mut S, &'v mut [u8]) -> R`. The table records
the observed Rust results and the proposed Alunan expectations.

| Callback behavior | Expected result |
| --- | --- |
| Update a counter and return the view length | Accept |
| Inspect a local subslice and return its length | Accept |
| Return a reference to an independent outer string that stays live | Accept |
| Save the view in persistent state | Reject |
| Save the view in a captured variable | Reject |
| Return the view as the fixed result | Reject |
| Return a derived slice in the error variant | Reject |

Also test a callback with an explicitly dependent result. Reject
overwriting the source before the result's last read and accept the
same write afterwards. Repeat through a generic forwarding function
and a loop. Require identical diagnostics with and without inlining.
