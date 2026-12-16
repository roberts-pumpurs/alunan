# 0020. Match and destructure values with explicit ownership

Status: Accepted

## Context

Where does grep handle a successful read followed by a failed close?
Search for `FinishError.Cleanup` and check which names the pattern binds.
Follow [`finish`](0018-finish.md) to verify the field order. The first
field holds the successful value, even though the outer result is an error.

## Decision

Use Rust-style `match` expressions. Each arm produces a value of the
match's result type. The compiler checks that the patterns cover every
possible input, including nested enum cases and [union members](0017-union-types.md).

Use `name: Type` to select a union member by type. An enum variant such
as `FinishError.Work` also identifies its member when unambiguous.

```text
type GrepError = OpenError | FinishError<Int, ReadError, CloseError>

fn exitCode(result: Result<Int, GrepError>) -> Int {
    match &result {
        Ok(count) => statusForCount(count)
        Err(error: OpenError) => 2
        Err(FinishError.Work(read)) => 2
        Err(FinishError.Cleanup(count, close)) => 2
        Err(FinishError.Both(read, close)) => 2
    }
}
```

The pattern `error: OpenError` selects the `OpenError` member. Because
the match borrows `result`, the binding `error` has type `&OpenError`.
In this example the errors own no resources. `statusForCount` takes
`&Int` and returns 0 for a positive count or 1 for zero. All four failure
cases return 2. A reader must follow `GrepError` and `FinishError` to
check coverage by hand. The compiler should name any missing case.

## Ownership in a pattern

For an existing owned aggregate, write the operation once on the input.
For example, given `result: Result<Buffer, ReadError>`, the pattern
`Ok(buf)` binds a different type in each of these expressions.

| Expression | Type of `buf` | What happens to `result` |
| --- | --- | --- |
| `match move result` | `Buffer` | The match consumes it. |
| `match &result` | `&Buffer` | The owner keeps it under a shared borrow. |
| `match &mut result` | `&mut Buffer` | The owner lends it exclusively. |

Reject a bare `match result` on this owner. Search for `move result` to
locate the transfer, then follow each arm to see where any resources go.
The [usual rules for moves and copies](0013-moves-and-copies.md) still
apply when a binding passes to another function.

Use the same patterns in `let` and `match`. A pair always has two
elements, so a plain `let` can bind both with one pattern.

```text
let (file, buffer) = move resources
let (readResult, closeResult) = &outcomes
```

A wildcard cannot abandon an [owned resource](0014-explicit-cleanup.md).
Reject `let (file, _) = move resources` if the second field owns a buffer.
Accept `let (file, _) = &resources` because the owner keeps the buffer.
The same rule applies to resources nested inside an error.

## Matching a pair inside Ok

In [the pair pattern](../../tests/programs/pair-pattern.alu), search
for `Ok((data,`. The first match reads both values. The second
borrows the buffer exclusively and clears it. The wildcard leaves
the string in the result. The final match moves both owners. It
prints `hi` and an empty line, then frees the string and the buffer.

A pattern that binds both positions covers every success. A second
`Ok(_)` arm would be unreachable. On a move, [ignoring a position](../../tests/programs/pair-pattern-lost.alu)
would abandon its allocation. A [view saved from an earlier arm](../../tests/programs/pair-pattern-stale.alu)
keeps the result borrowed through its last use. Run
`cargo test --locked pair_pattern` to check all three access modes,
coverage and cleanup after each allocation failure.

## Reborrowing a pair

Search [the swap example](../../tests/programs/pair-reborrow.alu)
for `let both = &mut pair`. The reference already permits writes.
The next line lends each position separately. After the swap, the
writer observes `right` before `left`. The deferred release takes
the pair in that same order. Declaring a [shared reference](../../tests/programs/pair-reborrow-shared.alu)
with `let mut` cannot give it write permission.

Run `cargo test --locked pair_reborrow`. The tests check release
order after a failed write and reject a view used after the swap.
They also compare the C emitted for [a pair of results](../../tests/programs/borrow-pair.alu)
before and after adding its type to the binding. Both declarations
permit the same borrows and produce identical C.

## Checks for the prototype

1. Remove the `Both` arm from `exitCode`. Report the missing case even
   though the function handles each failure separately.
2. Match a borrowed result, inspect its count and then move the result
   after the borrow ends. Reject the second move if the match took ownership.
3. Give `Cleanup` an owned buffer as its first field. Reject
   `Err(FinishError.Cleanup(_, close))` in a consuming match.

## Struct patterns

When the input identifies the struct, the pattern can omit its name
as in `let { file, ..rest } = move state`. The move consumes the original
binding. [ADR 0021](0021-typed-remainders.md) defines the type of `rest`.

## Borrowing individual fields

In [the borrowed pattern](../../tests/programs/borrow-pattern.alu),
`let { text, .._ } = &row` borrows only `text`. The call to
`row.reset()` can write the two other fields. The method borrows
both through `let { active, count } = &mut self`. Each binding
uses the same [explicit access](0023-mixed-field-borrows.md) and
last-use checks as a separate field reference.

A wildcard creates no binding. In [the owning example](../../tests/programs/borrow-pattern-owned.alu),
`let { ready, .._ } = &mut pending` leaves the buffer in `pending`.
After the last use of `ready.*`, a move extracts `data`. The
wildcard in the move can drop the Boolean. Swapping the field names
would abandon the buffer.

Run `cargo test --locked borrowed_patterns` for permissions and
[an overlapping write](../../tests/programs/borrow-pattern-stale.alu).
Run `cargo test --locked owned_results` for allocation and output
failures. A borrowed pattern can also bind
[a reference to owned storage](0023-mixed-field-borrows.md#views-of-owned-fields).

## Borrowing a remainder

In [the nested split](../../tests/programs/borrow-rest.alu),
`let { code, ..rest } = &mut row` binds a byte reference and a group
of references to the remaining fields. The next split borrows
`active` separately. The caller can update `row.active` after the last
use of `active.*` while it still needs `remaining.text`. An
[earlier write](../../tests/programs/borrow-rest-stale.alu) fails
at the original field.

A named remainder borrows every surviving field at the split.
In [the storage example](../../tests/programs/borrow-rest-owned.alu),
taking a byte view before the second exclusive split would conflict
with the new borrow of `data`. Taking it afterwards keeps only
`data` live across `rename`. The caller still owns both allocations.

Run `cargo test --locked borrowed_remainders`. The tests cover 144
combinations of field positions, permissions and reads. The nested
split emits the same C as direct access to `row` on the same lines.

## Inspecting a result pair

In [the pair example](../../tests/programs/borrow-pair.alu),
`let (size, _) = &outcomes` lends the first result. The wildcard
leaves the second available for `let (_, last) = &mut outcomes`.
Search for `match &size` and `match &mut last` to find the last use
of each loan. Only then can `move outcomes` transfer both results.
An [earlier move](../../tests/programs/borrow-pair-stale.alu) fails
at the transfer.

Both engines read the selected result at the match. The compiler
removes the borrow bindings after checking the last use. Current
pairs hold two scalar successes. Their errors can carry
[two payloads](../../tests/programs/borrow-pair-wide.alu). Run
`cargo test --locked borrowed_pairs` for 32 combinations of access,
position and last use, opposite branches, and a cached edit that
moves the transfer before the match.

## Matching a group of errors

Which failures can escape `filter` in [error-group.alu](../../tests/programs/error-group.alu)?
Search for `Err(e: Input)` and `type Input`. The arm selects every
`Issue` variant and both UTF-8 failures. `Err(move e)` forwards the original
tag and payload. The separate `WriteError` arm returns `Ok(false)`.

In a pattern, `Err(e)` accepts any error left after earlier arms.
The binding has the declared error union. Name a subset when the
destination accepts fewer types. The checker rejects an [alias with
an extra member](../../tests/programs/error-group-outside.alu) and
names the type outside the input. Matching by reference still prevents
returning the borrowed error by value.

Run `cargo test --locked error_group` for the six failures, a success
and edits that change coverage or ownership. The native backend checks
only the error tag. A whole-union pattern needs just the success test.

## Braced arms

Who releases `data` if `Stdout.line(line)?` fails? Search
[match-block.alu](../../tests/programs/match-block.alu) for `Ok(data)`
and `defer`. The release belongs to that arm. It runs once when
execution reaches the closing brace, returns early, breaks out of
the loop or propagates a write error. Allocation failure selects
the other arm and has no buffer to release.

Each braced arm introduces a scope. A final expression gives the arm
its value. Reaching the closing brace without one produces `Unit`.
An arm that always transfers control contributes no value to the
match. All arms that reach the next statement must agree on a type.
The next arm can reuse a local name. A [view of an arm's local
array](../../tests/programs/match-block-escape.alu) cannot leave it.

Run `cargo test --locked match_block`. The interpreter and native
tests count allocations, releases and writes. Both fail each
allocation and each write in turn.

## Matching a bound error

What offset did the decoder report? In [match-cause.alu](../../tests/programs/match-cause.alu),
search for `Wrapped.Inner(problem)` and `Issue.At(offset)`.
The outer pattern binds an error. The inner match needs only the
variants of `Issue` and the `Utf8Error` member. The earlier match
already ruled out `Ok`.

```text
match &problem {
    Issue.Empty => false,
    Issue.At(offset) => offset == 17,
    e: Utf8Error => e.incomplete(),
}
```

Use `match &problem` for inspection. Use `match move problem` to take
the error and transfer a selected member with `Err(move e)`.
A borrow of the outer result also borrows its errors. The checker
rejects moving those errors and [using a moved error](../../tests/programs/match-cause-moved.alu)
even when a single variant needs no runtime test.

Run `cargo test --locked match_cause` for edits to a nested enum,
a missing payload, a typed binding outside the union, and transfers
through a borrowed or owned match.

## Selecting a success by type

Can a failed read reach the numeric arm in
[ok-member.alu](../../tests/programs/ok-member.alu)? Search for
`Ok(n: Int)` and `Issue.Empty`. Both have tag zero. The match checks
for success before interpreting that tag as a scalar type.

A type pattern can select one scalar or a group. Search for
`Ok(value: Small)`, then follow `type Small` and `type Flag`. The
arm accepts a Boolean, a byte or a 32-bit unsigned integer. The
next match narrows `value` again with `flag: Flag`. Each binding
has the type named in its pattern. The first matching arm wins.
`Ok(_)` covers all remaining successes.

A borrowed match lets you read a scalar. To keep a group of scalars
after the match, use `copy value`. The checker rejects [moving the
group](../../tests/programs/ok-member-borrow.alu) through either
kind of borrow. A nested result stays borrowed too.

Run `cargo test --locked ok_member` to check all eight scalars,
two colliding error tags and [a missing Float](../../tests/programs/ok-member-missing.alu).
The checker rejects a group outside the input type and an arm whose
members earlier arms already covered.

## Borrowing an opened file

Who closes the file if the writer fails? Search
[file-borrow.alu](../../tests/programs/file-borrow.alu) for
`match &mut opened`. The success arm lends the writer to `save`.
The original result still owns the file. The next `match move opened`
takes the owner and closes it. `finish` preserves both errors if
the write and close fail.

A shared match can inspect the open outcome. Only an exclusive
borrow allows append. Neither borrow lets the arm [close the
file](../../tests/programs/file-borrow-close.alu) or move the owner.
The native code passes the writer to the helper. The close function
stays in the original result.

Run `cargo test --locked file_borrow`. The interpreter and native
hosts count one close after each successful open, including a failed
write. A failed open reaches neither the writer nor the close function.

## Named I/O failures

Which failures can skip the second write in
[explicit-discard.alu](../../tests/programs/explicit-discard.alu)?
Search for `WriteError.BrokenPipe`. The handler constructs the same
case that the caller matches. Follow `sendPair` to see which call
propagates it.

In [io-variant.alu](../../tests/programs/io-variant.alu), `inspect`
checks the write variants inside `Err` and the read variants on
a bound error. `ReadError.LineTooLong` identifies an explicit line
limit failure. [ADR 0119](0119-stream-failures.md) adds named host
causes. `ReadError.Failed` covers the remaining read failures.

`WriteError.BrokenPipe` and `WriteError.Full` cover broken pipes and
full storage. A host can also report an unnamed error. The [incomplete
writer](../../tests/programs/io-variant-missing.alu) needs an arm
such as `Err(_: WriteError)` for the other failures. Put specific
cases first. An earlier arm for the whole type would make them
unreachable.

Run `cargo test --locked io_variant`. Both engines use the existing
error tag and value. Tests inject read and write failures, check
the status and count the releases after a failed write. A borrowed
match observes the error before the next match consumes the result.
