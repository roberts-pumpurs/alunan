# 0018. Combine work and cleanup results with `finish`

Status: Accepted

## Context

If grep fails to read a file and then fails to close it, can the caller
see both errors? Search for `File.close` to find the release and
`FinishError.Both` to find code that handles both failures. Follow the
two arguments to `finish` to identify the operations that produced them.

## Decision

Use the standard library function `finish` to combine two completed
operations. The caller runs cleanup before calling `finish`. The function
takes ownership of both results and returns one result.

```text
enum FinishError<T, W, C> {
    Work(W),
    Cleanup(T, C),
    Both(W, C),
}

fn finish<T, W, C>(work: Result<T, W>, cleanup: Result<Unit, C>)
    -> Result<T, FinishError<T, W, C>>
```

| Work | Cleanup | Expected result |
| --- | --- | --- |
| `Ok(7)` | `Ok(())` | `Ok(7)` |
| `Err(r)` | `Ok(())` | `Err(FinishError.Work(r))` |
| `Ok(7)` | `Err(c)` | `Err(FinishError.Cleanup(7, c))` |
| `Err(r)` | `Err(c)` | `Err(FinishError.Both(r, c))` |

`Cleanup` preserves the successful value. If that value owns a buffer,
the caller still has to [release or transfer it](0014-explicit-cleanup.md)
on the error path. `Both` stores the work error first and the cleanup
error second, even when both have the same type.

## Reading the call site

[`File.close` consumes the handle](0019-cleanup-ownership.md) even on
failure. Neither error case gives the caller a file to close again.

```text
type GrepError = OpenError | FinishError<Int, ReadError, CloseError>

fn searchFile(path: &Path) -> Result<Int, GrepError> needs Fs {
    let file = File.open(path)?
    let count = countFileMatches(&file)
    let closed = File.close(move file)
    Ok(finish(move count, move closed)?)
}
```

If opening fails, the first `?` returns an `OpenError` before the caller
owns a file. The binding `count` holds the entire `Result<Int, ReadError>`,
so a failed read still reaches `File.close`. The final `?` propagates
`FinishError<Int, ReadError, CloseError>` into the
[`GrepError` union](0017-union-types.md). On success it yields an `Int`,
which `searchFile` wraps in `Ok`.

## Why use an enum inside a union?

Consider the alternative
`W | CleanupFailure<T, C> | Both<W, C>`. Suppose the work itself closes
another file and returns `W = CleanupFailure<Int, CloseError>`. If the
outer operation also uses `Int` and `CloseError`, the union counts the
first two cases as one type. The caller cannot tell which close failed.
The enum preserves that distinction at the cost of matching `Work`
to reach the original error.

## Checks for the prototype

1. Run the four cases in the table. After a successful open, expect one
   close attempt in each case.
2. Use `IoError` for both failures. Inject distinct errors and check that
   `Both` preserves their order and payloads.
3. Return an owned buffer from the work and fail cleanup. Reject a caller
   that drops the buffer from `Cleanup` without releasing or transferring it.

## Count results

The [count program](../../tests/programs/work-count.alu) returns
`Result<Int, ReadError>` alongside an independent cleanup result.
It uses a fixed cleanup failure to check that the caller can still
inspect the count. It does not open a file or combine the results.

Run `cargo test --locked work_count`. Both engines preserve 7 and
the largest positive `Int` on the 64-bit target through a typed
attempt, `?`, a pair and a match. The checker rejects an out-of-range
literal inside `Ok` and an [implicit conversion from usize](../../tests/programs/work-wrong-count.alu).

## Two-field errors

[work-cleanup.alu](../../tests/programs/work-cleanup.alu) runs all
four outcomes for an `Int` count. Both failures use `Utf8Error`.
The work error reports incomplete input at byte 2. Cleanup reports
an invalid byte at offset 1. The program inspects both errors through
a borrow and then moves the result. Swapping the fields fails the test.

The compiler accepts a scalar, a scalar union or an error as the first
field and an error as the second. Both errors can carry a [scalar
payload](#keeping-a-payload-in-each-cause). Run `cargo test --locked paired_errors` for
constructors, missing or reversed fields, matches and propagation.

The [buffer program](../../tests/programs/paired-buffer.alu) releases
the work buffer before returning an error. The owned case below
keeps that buffer live.

## Library implementation

Read [finish.alu](../../src/adr_0018_finish/finish.alu) to trace the
four outcomes. The compiler checks one copy of the body for each
combination of value, work error and cleanup error types. Aliases for
the same types share that copy. The graph points to the first call
that requested it. A local function named `finish` takes precedence.

[finish-count.alu](../../tests/programs/finish-count.alu) counts
simulated closes and propagates the combined error into a union.
[finish.alu](../../tests/programs/finish.alu) checks the order of two
UTF-8 failures. Run `cargo test --locked finish_outcomes` for both
engines, missing arms, type errors and edits to a previous build.

## Who owns the value after cleanup fails?

In [finish-owned.alu](../../tests/programs/finish-owned.alu), follow
`finish(move work, move closed)?` through the return type of `complete`.
The same allocator identity appears in `Ok` and `FinishError.Cleanup`.
A consuming match must bind and release or transfer the owner in both
arms. [Discarding it](../../tests/programs/finish-discard.alu) fails
at the pattern. A borrowed match can ignore the owner.

[finish-string.alu](../../tests/programs/finish-string.alu) reads a
string through a shared borrow of the error. An exclusive borrow then
appends `!`. If growth fails, the caller still owns the original string.
Run `cargo test --locked finish_owned` to check the bytes, allocation
requests and releases. The [layout probe](../research/error-layout.md#owned-values-on-the-error-path)
checks that the cleanup error cannot overwrite the buffer length.

When the work value owns storage, `?` must preserve the success type
and its allocator. A [retry handle](#returning-a-retry-handle) has its
own allocator identity in the cleanup error.

## Returning a struct after failed cleanup

Can a caller still read the buffer after `close` fails? In
[the package example](../../tests/programs/finish-record.alu), search
for `FinishError.Cleanup(p, c)`. The first match inspects both the
package and the UTF-8 error. The second match changes the package
count through an exclusive borrow. The consuming match hands the
package to `consume`, which verifies the new count and releases the
buffer. On a work failure there is no package to release.

Run `cargo test --locked finish_record` for both engines and the four
combinations of allocation and cleanup outcomes. The compiler rejects
a [discarded package](../../tests/programs/finish-record-lost.alu)
and [propagation to another allocator](../../tests/programs/finish-record-wrong.alu).
The [native layout](../research/error-layout.md#owned-structs-in-cleanup-failures)
reserves a separate word for the error offset only when the error
can contain an owner. As with other struct results, the package must
own storage and contain no borrowed views.

## Returning an enum after failed cleanup

In [finish-enum.alu](../../tests/library/finish-enum.alu), closing fails
after the reply. The caller recovers `Phase.Replied` from the first field
of `FinishError.Cleanup`. The [TCP scope](0145-typed-tcp-results.md)
uses this rule to keep the callback's result across a failed close.

## Returning a union after failed cleanup

Which value survives if the work returns `1u8` and the close fails?
In [finish-union.alu](../../tests/programs/finish-union.alu), follow
`read`, `finish` and `Combined.Cleanup` to `same`. The match selects
the byte arm. A successful `true` has the same payload bits and a
different member tag.

The native error header uses the first cause byte for the member tag
when the first field holds a union. The second cause byte still names
the cleanup error. The payload words keep the value and the cleanup
code. This uses the existing 24-byte layout for two-field errors.

Run `cargo test --locked finish_union`. Both execution paths check five
work outcomes with and without a close failure. Reordering the value
union preserves the specialization. [Removing a member from the error
type](../../tests/programs/finish-union-wrong.alu) fails at `?`.

## Several possible failures on each side

Can a caller tell which operation returned a truncated UTF-8 sequence?
In [finish-error-unions.alu](../../tests/programs/finish-error-unions.alu),
both operations return the same `Trouble` union. Follow the arguments
of `inspect` in the `Combined.Both` arm. The first failure carries
offset 2 and reports incomplete input. The second reports an invalid
byte at offset 1.

Each side can name a different union of built-in errors and fieldless
enums. Each cause byte records the actual error. The two payload words
keep their original order. Wrapping a union with `mapErr` requires a
constructor that accepts every possible member. The compiler checks every
payload variant after it resolves all aliases.

Run `cargo test --locked finish_error_unions` for all 16 combinations,
an equivalent alias, a narrower constructor and a [missing work
error](../../tests/programs/finish-error-unions-narrow.alu).

## Keeping a payload in each cause

Can `finish` distinguish `Issue.Bad(true)` from `Issue.Bad(1u8)`?
In [nested-cause.alu](../../tests/programs/nested-cause.alu), follow
`Combined.Both` to the two calls to `inspect`. Both values have the
same bits. Each cause keeps its own enum variant, scalar union member
and payload. The same rule applies to `mapErr(Wrapped.Inner)` and
direct construction with `Wrapped.Inner(Issue.Bad(1u8))`.

A nested enum can mix fieldless variants with variants carrying one
scalar, scalar union or [fieldless enum](0165-nested-enum-fields.md).
Its payload variants must appear in the first 255 positions. The [layout comparison](../research/error-layout.md#nested-scalar-causes)
explains this prototype limit. The checker rejects [recursive
causes](../../tests/programs/nested-cause-recursive.alu) and a pair
inside either side of FinishError. A [single-field wrapper](0159-wrapped-transfers.md)
can use both words for a transfer count and its cause.

Run `cargo test --locked nested_cause` for 25 combinations, both sides
of the variant limit and changes to a type alias. In the [owned
example](../../tests/programs/nested-cause-owned.alu), a failed close
returns the original buffer alongside a full-width error code. Run
`cargo test --locked finish_owned` for native allocation, close and
output failures under sanitizers.

## Keeping a file after another operation fails

Does a successful open still require a close if cleanup fails?
In [finish-file.alu](../../tests/programs/finish-file.alu), search
for `let file = finish` and `FinishError.Cleanup(owner`. The
question mark forwards the error with the open file inside it.
The caller borrows the writer through `&mut result` and then moves
the owner to `close`. The test uses an invalid UTF-8 suffix to
give the separate cleanup operation an observable error offset.
The close consumes the file even when it fails.

[The struct version](../../tests/programs/finish-file-record.alu)
updates a counter through the borrowed result. The final split
recovers the counter and the file under the original policy and
grant. [Changing the grant](../../tests/programs/finish-file-grant.alu)
fails at the question mark.

Run `cargo test --locked finish_file`. Both execution paths exercise
successful and failed cleanup against each of the five open, append
and close outcomes. The [layout probe](../research/error-layout.md#files-in-cleanup-failures)
checks the file callbacks and error payload in the same result.

## Returning a retry handle

Search [finish-recovery.alu](../../tests/programs/finish-recovery.alu)
for `let count = finish`. A successful call yields a byte count and
`shutdown` returns a flag. The error still carries the count when
only close failed. When both operations failed, the work error carries
the partial count. In both cases the caller takes the ticket and
close reason with `let (ticket, reason) = move pending`.

The [library function](../../src/adr_0018_finish/finish.alu) moves
the cleanup pair as one value. A consuming match must bind it on
both failure paths. A borrowed match can inspect the work value
or error while leaving the pair in place. The compiler rejects
[losing the pair](../../tests/programs/finish-recovery-lost.alu)
and changing its allocator through `?`.

Run `cargo test --locked finish_recovery`. The interpreter and
instrumented native code check four outcomes with and without a
successful allocation. [Direct construction](../../tests/programs/finish-recovery-direct.alu)
checks the largest `u64` alongside the second error variant and
the ticket. See the [layout measurements](../research/error-layout.md#retry-handles-in-cleanup-errors).

### Recovering two owners

In [the snapshot program](../../tests/programs/finish-recovery-buffer.alu),
search for `finish(move work, move closed)?`. A successful snapshot
owns five bytes. If close fails, `FinishError.Cleanup(data, pending)`
also owns the four bytes in the database ticket. The question mark
transfers both to the caller. A shared match can read the snapshot
length. A consuming match must bind both owners.

The caller defers the buffer release and retries close first.
[The string example](../../tests/programs/finish-recovery-string.alu)
defers the retry and releases the string first. Both programs keep
their release order when writing fails. When the second allocation
fails, only the database needs cleanup. If close also fails, the
ticket comes back in `FinishError.Both`.

The compiler currently requires one allocator identity for both
owners and the same storage type on success and in `Cleanup`.
It rejects [different allocators](../../tests/programs/finish-recovery-buffer-brand.alu)
and [dropping the snapshot](../../tests/programs/finish-recovery-buffer-lost.alu).
The ticket must own storage without borrowed views. Its reason
must be one error type without payloads.

Run `cargo test --locked finish_recovery` and the
[layout probe](../research/error-layout.md#two-owners-in-one-error).
