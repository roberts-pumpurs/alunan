# 0054. Use scalar comparisons to rule out borrow conflicts

Status: Accepted

## Context

Can `left.clear()` invalidate the bytes that `inspect` reads? Search
for the borrow, the write and the two values that control them.

```sh
rg -n 'left\.bytes|left\.clear|index|mid|inspect' docs/adr/0054-borrow-conditions.md
```

```text
let line = if index < mid { left.bytes() } else { right.bytes() }
if mid <= index {
    left.clear()
}
inspect(line)
```

Assume distinct buffers and immutable `usize` inputs. Follow both
comparisons. At equality the program borrows `right`, so clearing
`left` is safe. Changing the first comparison to `<=` breaks that
guarantee. A reader must now compare two expressions. Saving the
choice in a [named Boolean](0053-conditional-borrows.md) makes a
repeated decision easier to find.

## Decision

Use [refinement facts](0034-general-refinements.md) to exclude
impossible conflicts between a live local borrow and an access.
Use immutable Booleans, comparisons between values of the same
unsigned type and conjunctions of those conditions. A programmer can
write ordinary guards without proof annotations.

1. Find the live borrows that could conflict with the access. Apply
   ownership, last use, field permissions and the same-Boolean rule
   first. Grep can already clear `pending` after `report`.
2. For each remaining conflict, ask whether the conditions that
   selected the borrow and the conditions reaching the access can
   hold together. Use only facts established independently before
   the access. The proposed write cannot justify itself.
3. Allow the access only when every conflict is impossible. Keep
   the programmer's guards. Add no hidden branch, runtime tracking
   or allocation.

The checker must combine comparisons. In the example above,
`mid <= lower && lower <= index` also permits the clear. Removing
`mid <= lower` loses the guarantee.

## When a value changes

The comparison selecting a borrow refers to the value at that point.
Insert `index = next` between the two tests with a mutable local.
With `index = 0` and `mid = 1`, the first test borrows `left`.
If `next = 1`, the second test clears that same buffer.

Use reassigned scalars only once the checker tracks the value at
each use separately. Until then, forget the relationship and retain
all possible sources. Apply the same restriction at a loop boundary.
Do not infer that repeated calls see unchanged mutable storage.

Keep the [declared dependencies](0024-permission-aliases.md) across
calls. A result declared `from { a, b }` can borrow either input.
The caller cannot infer which one from a comparison in the callee.
[ADR 0055](0055-disjoint-borrows.md) applies these comparisons
to separate parts of one buffer.

## Diagnostics and checks

Use the [per-function work limit](0034-general-refinements.md).
Reject an inconclusive check and explain the missing relationship.
When the checker has a concrete conflict, show the conditions, values
and last use. For the edited `<=` example, zero for both inputs
selects `left` and also reaches the clear.

Run the [comparison experiment](../research/refinement-borrows.md).
In the compiler, repeat the cases with an early return and a derived
view. Check that removing an essential guard causes a diagnostic and
that native code contains no extra test. Measure the number of
queries and edit time separately from the solver microbenchmark.

## Saved counts

Search for `index` in [guarded-snapshot.alu](../../tests/programs/guarded-snapshot.alu).
Both comparisons use one count taken after an early return.
[Assigning a new count](../../tests/programs/guarded-snapshot-reset.alu)
breaks the proof. A block outside a control-flow cycle executes at
most once per call, even when it follows a loop. The checker can use
a single definition there as a stable input. It keeps repeated reads
of a changing loop counter independent.

Run `cargo test --locked guarded_snapshot`. The [measurements](../research/refinement-borrows.md#snapshots-outside-the-entry-block)
include query counts and the cost of checking an edit.

## Unsigned guard widths

Can this write invalidate a live view of `data[0]`?

```text
if count > 4294967295 { data[0] = b'Y'; }
```

Search for the declaration of `count`. A [u32 count](../../tests/programs/guard-width.alu)
cannot reach the write. A [u64 count](../../tests/programs/guard-width-overlap.alu)
can reach it at 4294967296. The checker uses the upper bound of
`u8`, `u32`, `u64` or `usize` for each parameter, saved result and
success value of `?`. It keeps each bound in the cached proof.
Changing the byte written leaves the proof valid. Changing a guard
operand, its width or a range endpoint can require a new proof.

Run `cargo test --locked guard_width` for all 36 pairs of comparison
operators at each width, edits with cached proofs and both execution
paths. Run `cargo test --locked disk_cache` for edits to unrelated bytes.

## Repeated length guards

In [length-guard.alu](../../tests/programs/length-guard.alu), can
the loop write to `left` while `line` borrows it? Search for
`saved`. Both names refer to `data`, so `data.len() < mid` and
`mid <= saved.len()` cannot both hold. The compiler tracks the
length even when the comparisons run on every iteration. It also
knows the lengths of fixed arrays, literals and lists of text parts.

[Changing the source](../../tests/programs/length-guard-other.alu)
allows a conflict with lengths zero and one at `mid = 1`.
[Clearing a buffer](../../tests/programs/length-guard-clear.alu)
between two length reads can change the second answer. Each call
to `buffer.len()` creates a fresh view.

Run `cargo test --locked length_guard`. The native code has three
branches, one each for the loop, the choice and the write. Comparing
`alunan check` with `b011e30` on all 471 previous test programs
preserved every exit status. Four diagnostics gained a length
alongside the conflicting indices or writes.

## Parameter contracts

In [borrow-contract.alu](../../tests/programs/borrow-contract.alu),
search for `data[index]`. The prefix ends before `end`. The
signature requires `end <= index`, so the write cannot change a
byte in that prefix. The caller must also prove `index < data.len()`.

The second function permits two values for `i`. Zero skips the
write. The full length selects the other array. The checker uses
the same comparisons for both the borrow and the call. It can
use a clause about incoming parameters while those values remain
stable. If a clause mentions a parameter that can change, the
checker drops the whole disjunction.

Run `cargo test --locked borrow_contract`. The tests cover all nine
pairs of alternatives drawn from zero, one and the length. They
also compare a warm check with a clean check after [weakening the
contracts](../../tests/programs/borrow-contract-overlap.alu) and
after [changing the calls](../../tests/programs/borrow-contract-caller.alu).
The first edit reports both writes. The second reports both arguments.
The generated C retains only the two source branches in `write`.

## Length after a choice

In [length-guard-join.alu](../../tests/programs/length-guard-join.alu),
search for `saved`. An `if` selects a view once before the loop.
Every iteration sees the same length, so the two guards exclude
each other. The compiler gives that length one symbol. It cannot
assume the choice always selects `data` or always selects `other`.

[Reading a different length](../../tests/programs/length-guard-join-other.alu)
allows a conflict. The diagnostic marks the guards and the last use.
It omits example values when a guard depends on a choice the solver
cannot reconstruct. A choice inside the loop can change on each visit.

Run `cargo test --locked length_guard` for both arm orders, a `match`,
and edits that use the length of either input in the second guard.

## Helpers in parameter bounds

In [borrow-contract-helper.alu](../../tests/programs/borrow-contract-helper.alu),
can `data[index] = b'!'` change the borrowed prefix? Search for
`end` and the return type of `min`. The prefix ends at or before
the minimum. The minimum cannot exceed `index`. [Dropping that
promise](../../tests/programs/borrow-contract-helper-weak.alu)
allows `index = 0` and `end = 1` under the declared contract.

The compiler expands the [helper contracts](0044-pure-functions.md)
before checking loans. The borrow proof uses the assumptions on
entry. The arithmetic checker still checks the helper body, the
requirements on its inputs and each call to `replace`.

With [constant inputs](../../tests/programs/borrow-contract-literal.alu)
the interpreter can supply the answer before the compiler looks up
a proof. [Changing the body](../../tests/programs/borrow-contract-literal-overlap.alu)
changes `last(3)` from two to three. A write at index two can then
overlap the prefix. Run `cargo test --locked borrow_contract` to
compare warm and clean checks. Both valid examples emit zero C
branches and no calls to the numeric helpers.
