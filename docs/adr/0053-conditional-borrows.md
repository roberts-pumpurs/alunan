# 0053. Remember which branch supplied a borrowed view

Status: Accepted

## Context

Can [grep](../../examples/grep.alu) move `pending.clear()` above the
write? Start with the two expressions that supply `line`.

```sh
rg -n 'let part|let line|pending\.bytes|report\(line|pending\.clear|defer' examples/grep.alu
```

A complete line borrows `chunk` through `part`. A split line borrows
`pending`. Follow both arms to the last use in `report`. Clearing
`pending` before that call would invalidate a possible input.

## Decision

Infer the sources of a local borrow across `if` and `match`. Keep
`line` a `Bytes`. Add no syntax, runtime source tag or hidden check.

Check each arm independently. Reject a reference that would outlive
its storage. At the join, include every possible borrow carried by a
value that reaches the join. A returning arm contributes nothing to
that value. Check the return and its cleanup separately.

**Remember a choice made by an immutable Boolean.** When a later
branch tests the same binding, exclude sources that require the
opposite value. In this example, `left` and `right` are distinct
buffers and `takeLeft` is an immutable parameter.

```text
let line = if takeLeft { left.bytes() } else { right.bytes() }
if takeLeft {
    right.clear()
}
report(line, pattern)
```

Accept the clear. It runs only when `line` borrows `left`. Reject
`left.clear()` at the same site. Reject an unconditional clear of
either buffer before `report`. For an `else` branch, use the false
value. Treat `!takeLeft` as a test for that false value. Apply the
same rule to Boolean arms of `match`.

Search for `takeLeft` to find both the choice and the use that
depends on it. Check that they refer to the same binding. This costs
one more lookup than placing the clear inside the first arm. It lets
a programmer keep the choice and the subsequent work separate.

## Where the rule stops

Use the identity of the binding for this execution. Two reads of
mutable state can differ. A new binding with the same spelling or a
fresh value on the next loop iteration cannot stand in for the old
one. If the checker loses the relationship, keep all possible sources.
When a conflict remains, reject the access.

A programmer can save the decision once in ordinary code.

```text
let takeLeft = index < midpoint
let line = if takeLeft { left.bytes() } else { right.bytes() }
if takeLeft {
    right.clear()
}
report(line, pattern)
```

Changing `index` later leaves the saved Boolean intact.
[ADR 0054](0054-borrow-conditions.md) also allows different
comparisons when the compiler can prove they exclude a conflict.

Follow derived views through their [last use](0012-ownership.md)
on each path. Apply conflicts to [overlapping storage](0023-mixed-field-borrows.md).
An unrelated field stays available. In grep the temporary borrow ends
when `report` returns. Success permits `pending.clear()`. Failure
leaves through the [scheduled release](0052-defer.md).

Across function boundaries, use the [declared dependencies](0024-permission-aliases.md).

```text
fn choose(a: &[u8], b: &[u8], takeA: Bool) -> &[u8] from { a, b }
```

The caller protects both inputs. The signature leaves open which
one `true` selects. Inlining the body must never change acceptance.

## Checks for the prototype

- Accept the pilot. Move the clear before `report` and point to
  `pending.bytes()`, the clear and the later read in the diagnostic.
  Preserve these source locations in the [control-flow graph](0036-compiler-architecture.md).
- Read a subslice after the clear. Reject it even if the original
  binding has no further uses. Reject a view into an arm's local owner.
- Repeat the two Boolean examples with `match`. Test both values,
  a different Boolean and a view carried into another iteration.
- Replace the local choice with `choose`. Reject the early clear.
  Compare the [Rust probes](../research/conditional-borrows.md#rust-experiment)
  with the [guard checks](../research/refinement-borrows.md).

## Named fields

In [the field example](../../tests/programs/field-choice.alu),
`take` guards a write to `row.n`. The later read through `saved.*`
requires `!take`. Both paths reach the second branch, so tracking
the last use alone rejected this program. The loan checker now
tracks the guards on the write and the later use together.

Run `cargo test --locked conditional_fields`. Replacing the second
test with a different Boolean fails. With integer parameters, a
write guarded by `i < j` can precede a read guarded by `i >= j`.
Changing the read guard to `i <= j` fails.

## Selecting a byte reference

In [byte-choice.alu](../../tests/programs/byte-choice.alu),
`let p = if first { data.ptr } else { &mut data[1] };` borrows one
byte. When `first` holds, a write to byte one leaves `p.*` valid.
A [write to byte zero](../../tests/programs/byte-choice-conflict.alu)
would conflict. The same guard lets a later `match` choose a shared
reference. Both arms must agree on access. A reference into an
array declared inside one arm cannot escape that arm.

Run `cargo test --locked byte_choice`. The tests interchange `if`
and `match` at each choice, then change each of four writes to touch
the selected byte. Native execution keeps the five conditions from
the source and stores no tag to identify the chosen array.

## Selecting a scalar field

Which field changes at `p.* = b'X'` in
[selected-field.alu](../../tests/programs/selected-field.alu)?
Search for `let p`, `first` and `p.*`. The two arms supply different
fields of the same row. The next branch can update the other field.
Both engines keep one address for the selection. Only the checker
needs the list of possible fields and the conditions on each loan.

Each arm must supply the same scalar type and access. A
[conflicting write](../../tests/programs/selected-field-conflict.alu)
reports the borrow, the write and the later use. A field in a
[branch-local struct](../../tests/programs/selected-field-escape.alu)
cannot survive the branch. A method needs the declared permission
for every field it selects.

In [selected-field-refined.alu](../../tests/programs/selected-field-refined.alu)
the left field must stay below four and the right field must stay
positive. The compiler checks both contracts at `p.* += 1`. The value
read through `p.*` then fits the array. A later read by field name
can see the old or the new value. The checker drops the old numeric
facts for both possible targets. It keeps facts about a
[third field](../../tests/programs/selected-field-bound.alu).

Run `cargo test --locked selected_field`. Native tests count the four
branches in the source and compare both choices with the interpreter.
The checker still requires a write to satisfy all candidate fields
even inside a guard that would exclude one of them.

## Selecting a shared buffer or string field

In [selected-storage.alu](../../tests/programs/selected-storage.alu),
search for `first`, `p.*.bytes()` and `Stdout.line(part)`. The first
branch borrows a buffer. The second clears the other buffer. The
borrow lasts through the last read of the subslice. [Clearing the
left buffer unconditionally](../../tests/programs/selected-storage-conflict.alu)
would invalidate the bytes when `first` is true.

The [string example](../../tests/programs/selected-storage-text.alu)
selects a field with `match`. Use `p.*.asStr()` to borrow the text
and `p.*.len()` to read its byte count. Both arms must lend the same
owner type with the same allocator identity. The shared reference
permits no writes.

The compiler can read the address and length at the choice because
the shared loan prevents changes through the last use. Each engine
keeps one view. The generated C has the two source branches and no
field tag. Run `cargo test --locked selected_storage` for both
choices, each failed allocation, a failed write and release order.
The tests also pass the view and a mutable field permission to one
call in either argument order.

### Fields from different allocators

Search [the invalid selection](../../tests/programs/selected-storage-brand.alu)
for `Row<S>` and `Row<T>`. Both fields come from the declaration
`Row<A>`. Using the declaration's allocator for both references let
the checker mistake `S` for `T`. Resolve each field on its own
receiver before comparing the arms of `if` or `match`.

[The byte view example](../../tests/programs/selected-storage-views.alu)
calls `.bytes()` in each branch. The resulting `Bytes` carries a
borrow of the selected field. It needs no allocator. Even if the
host refuses the first allocation, the five bytes in the local arena
remain available. Run `cargo test --locked selected_storage`.

## Selecting a mutable storage field

Which buffer does `p.*.clear()` change? Search
[selected-storage-mut.alu](../../tests/programs/selected-storage-mut.alu)
for `let p` and `first`. Each arm lends the address of a buffer header.
Both engines read the current length at each use. The generated C
branches once to select the address. It carries no field tag.

The [string example](../../tests/programs/selected-storage-mut-text.alu)
clears the opposite field while a view of the selected text is live.
[Clearing the selected field](../../tests/programs/selected-storage-mut-stale.alu)
must wait until after the last read, even through a subslice.
The same rule applies to a write by field name.

A [method](../../tests/programs/selected-storage-mut-method.alu)
can select two fields on one receiver even when its permissions
hide the allocator name. The compiler used to assume that name
was present and panic. For [two receivers](../../tests/programs/selected-storage-mut-hidden.alu)
the signature must establish the same allocator on both.

In [a borrowed result](../../tests/programs/selected-storage-mut-result.alu),
follow `line` back through `p` and `Ok(r)` to `result`. Tracking only
the field lost the borrow of the enclosing result. That allowed a
[release before the last read](../../tests/programs/selected-storage-mut-result-stale.alu).
The checker now carries the result loan through the address and
each derived view. Run `cargo test --locked selected_storage`.

### Appending through the selected address

Can `appendGrowing(&mut dst.*, src.*.bytes(), alloc)` release its own
input? Search [the buffer example](../../tests/programs/selected-storage-append.alu)
for `dst`, `src` and `first`. Both choices use the same Boolean and
select opposite fields. If either choice changes, the checker must
still prove that the two fields differ on every path to the append.

With `first` true, the program appends `east` to `west`. Growth requests
eight bytes and releases the old four-byte block. If the allocator
refuses that request, the destination still contains `west`. The
program clears the other buffer and reuses its capacity for `!`.

Growth requires the destination's allocator and both `Alloc` and
`Free`. In [the string example](../../tests/programs/selected-storage-append-text.alu),
`mark` can omit the allocator because `appendWithinCapacity` returns
`Full` if the two bytes of `é` do not fit.

Which fields must a caller keep alive after
[`update`](../../tests/programs/selected-storage-return.alu) returns?
Read `from { row.left, row.right }`. Inside `update`, the checker
tracks writes through `dst` as well as by field name. The local
address disappears on return. The caller must keep both possible
sources unchanged through the last read of `line`.
