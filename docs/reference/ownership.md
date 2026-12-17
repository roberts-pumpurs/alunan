# Moves, loans and cleanup

This chapter of the [Alunan language reference v1](README.md) covers
ownership of local values and storage. The compiler remains experimental.
[ADR 1201](../adr/1201-ownership-conformance.md) traces the checks.

## Check the store index

Check the [growth caller](../../examples/store-index/tests/growth/src/main.alu)
from the repository root with `alunan` on your path.

```sh
(cd examples/store-index/tests/growth && alunan check --locked)
```

Expect status 0 and no output. In [`rebuild`](../../examples/store-index/src/lib.alu),
[`put`](../../examples/ordered-bytes/src/lib.alu) borrows the sequence
with `&mut entries` and takes the new record with `move entry`.
The [index builder](../adr/0630-store-index.md) frees the sequence if
insertion fails. On success it returns the sequence to `exercise`
with `Ok(move entries)`.

## Moves

A [move](../adr/0013-moves-and-copies.md) transfers an existing value
to a new binding, a parameter or a result. The old binding can no longer
supply that value. After a branch, a read must be valid on every path
that reaches it. A fresh value such as `Sequence.empty()` has no previous
owner to name with `move`.

Structs require an explicit transfer. A struct that declares
`implements Copy` also permits `copy`, which leaves the original
binding usable. Copying a view copies the reference to the same storage.

| [Case](../../tests/conformance/ownership/moves.py) | Accepted | Rejected edit and primary span |
| --- | --- | --- |
| `LABEL` | `let saved = move label;` then read `saved.text`. | Omit `move` and the error covers `label`. Read the old binding instead and it covers `label.text`. |
| `copied` | Declare `Label implements Copy` and read both labels after `copy label`. | Without the declaration, the error covers `copy label`. |
| `BRANCH` | The path that calls `take(move item)` returns before the field read. | Remove that return and the error covers `item.value`. |

For an [owned resource](../adr/0014-explicit-cleanup.md), the move also
transfers responsibility for cleanup. Each normal exit must account for
the resource exactly once. Release it or transfer it to another owner.
An early return through `?` counts as an exit.

## Loans and last use

A [borrow](../adr/0012-ownership.md) lends access and leaves the owner
responsible for cleanup. Several shared loans can overlap. A mutable
loan needs exclusive access to the borrowed storage. A view keeps its
loan live through the last use of the view or a view derived from it
on each path. The owner can reuse the storage after that use, even
in the same block.

In `exercise`, [`entries.items()`](../adr/0380-typed-sequences.md)
lends the initialized records to `entryAt` and `lookup`. Both calls
return records of offsets. Reading `last.keyStart` and `middle.keyStart`
uses the returned records. Neither read needs the sequence.

The [loan cases](../../tests/conformance/ownership/moves.py) check
[disjoint byte ranges](../adr/0055-disjoint-borrows.md) and
[uses across calls](../adr/0060-loan-analysis.md).

| Case | Accepted | Rejected edit and primary span |
| --- | --- | --- |
| `LABEL` | Borrow `&buf[0..1]`, write to `&mut buf[1..2]`, read `saved.text`, then write to `buf[0]`. Both engines check `a` then `cb` in memory. Changing the second write to `x` produces status 2. | Widen the first write to `&mut buf[0..2]`. The error covers that argument. |
| `copied` | Read both views before the second write. Both engines check `a`, `a`, then `cb` in memory. | Read `label.text` after the second write. The error covers `&mut buf[0..1]`. |
| [Growth caller](../../examples/store-index/tests/growth/src/main.alu) | Write `log[0]` after the second `exercise` call. | Move the write before `exercise(data, alloc)`. The error covers `log[0]` and points to the call and `&log[0..n]`. |

## Deferred cleanup

[`defer`](../adr/0052-defer.md) reserves the binding's final move
for an infallible release. The owner remains available for borrows
until the release runs. A second move cannot cancel the reservation.
On exit, evaluate the result, run the releases, then deliver the result.
Only declarations reached on that path count. Run them in reverse
declaration order within each scope, starting with the innermost scope
that control leaves.

[`errdefer`](../adr/0051-error-cleanup.md) schedules a release on error.
On a successful return the owner must still release or transfer the resource.

| [Checked edits](../../tests/conformance/ownership/moves.py) | Accepted | Rejected edit and primary span |
| --- | --- | --- |
| [Growth caller](../../examples/store-index/tests/growth/src/main.alu) | `defer Sequence.free(move entries, alloc)` permits both lookups. Both engines exit 0 without output. | Omit `move` and the error covers `entries`. Omit only `defer` and the immediate free invalidates the first `entries.items()`. |
| [Competing move](../../tests/programs/deferred-owner-moved.alu) | Return `Unit` after scheduling `release`. | Return `move message` instead. The error covers the return value and points back to `release(move message, alloc)`. |
| [Missing release](../../tests/programs/errdefer-leak.alu) | `defer` covers both the allocation error and success. | With `errdefer` alone, the error covers `Ok(())` and points to `Buffer.empty()`. |

### Which strings does each exit release?

In [cleanup.alu](../../tests/conformance/ownership/cleanup.alu), `acquire`
allocates `"A"` in a two-byte arena. If the second string fits, the pair
moves to `show`. Both releases run on either return from `show`.
When `"BB"` fails to fit, `?` leaves `acquire` through its `errdefer`.
Control never reaches either declaration in `show`.

The [mutation](../../tests/conformance/ownership/cleanup.py) swaps the two
declarations in `show`. The table numbers allocations in request order.
The interpreter and native executable must produce the same bytes and
status for both versions. All runs require empty stderr.

| Arguments | Path | Status | Stdout | Native releases | Native releases after swap |
| --- | --- | ---: | --- | --- | --- |
| None | Normal return | 0 | `A\nB\ndone\n` | 2 then 1 | 1 then 2 |
| `early` | Return after the first write | 0 | `A\ndone\n` | 2 then 1 | 1 then 2 |
| `too long` | Second allocation fails | 1 | `full\n` | 1 | 1 |

The [native probe](../../tests/native_arena.c) checks both request sizes,
each released address and its arena, and one reset with no live blocks.

## Run the cases

Set `ALUNAN` to an absolute compiler path. Run the
[ownership suite](../../tests/conformance/ownership/run.py) with Python 3
on a 64-bit host with the [native build tools](../../tests/conformance/README.md).

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -B tests/conformance/ownership/run.py
```

The runner keeps the package copies, home directory, caches and binaries
in temporary directories. Each command has a 120-second limit.
For a rejected program, `check --json` must exit 1 and locate the error
in the original UTF-8 bytes. [Version 1](../adr/0700-check-diagnostics.md)
counts from zero and excludes the end offset. The cases compare primary
and related labels. The expected messages describe this compiler version.

## Coverage limits

The interpreter command exposes no allocator events. Its output alone
cannot distinguish the swapped releases. The [interpreter allocator tests](../../src/adr_0004_allocation/tests.rs)
use a counting allocator for [a separate pair of buffers](../../tests/programs/buffer-pair.alu).
Search for `buffer_pair_releases_in_reverse_order_at_the_current_owner`.

The suite covers normal host exits, including returned errors.
It does not exercise process abort, task cancellation, foreign destructors,
WASI or board targets. See the [ownership checks](../ownership-correctness.md)
for separate tests of loops, field loans and allocator reuse.
