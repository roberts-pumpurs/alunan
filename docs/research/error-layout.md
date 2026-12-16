# Preserving the cause of an error

When `utf8(bytes).mapErr(SearchError.Decode)` fails, the caller needs
the byte offset and the reason validation stopped. A second variant can
wrap the same error type. The caller must distinguish them without
losing either piece of information.

Run `python3 docs/research/pilot/error_layout.py` on arm64 macOS. The
[model](pilot/error_layout.py) compares a packed 32-bit tag with two
named 16-bit fields in the space before the value. Each model checks
256 tags and values near the machine limit. Each timed run then wraps
and unwraps eight million results through two non-inlined functions.
One result in four fails. The script checks the sum and alternates the
order over ten runs.

| Representation | Bytes per result | Executable code bytes | Median CPU ms |
| --- | ---: | ---: | ---: |
| Packed tag | 16 | 352 | 8.994 |
| Named fields | 16 | 336 | 8.899 |

Apple Clang 21.0.0 compiled both at `-O2`. The timing difference is
too small to justify a speed claim. Choose named fields. They fit in
the same space, produced 16 fewer code bytes in this model and let a
reader follow `cause` and `variant` in generated C without decoding a
mask. The [runtime](../../src/adr_0039_native_backend/runtime.c) reserves
variant zero for plain errors. The source declaration index plus one
identifies a wrapper. An error payload can occupy any of the first
65,535 positions. The original layout supported one wrapper
around a built-in error or a fieldless enum. The next experiment tests
two independent causes.

Run `cargo test --locked map_err` and `cargo test --locked owned_results`
for the compiler tests. They cover payload recovery across result
layouts, failed allocation and output, borrowed access and a move after
the borrow. The C model measures only the two layout choices.

## Two fields

Run `python3 docs/research/pilot/paired_errors.py` on arm64 macOS.
The [model](pilot/paired_errors.py) compares two complete leaf results
with a flat pair. It checks all 65,536 ordered pairs of tags, including
the incomplete UTF-8 tag 255. One value sits near the machine limit.
The timed loop constructs four million pairs, reads both positions
and weights the fields differently in the checksum. Ten runs alternate
the order. Apple Clang 21.0.0 compiled both at `-O2`.

| Representation | Bytes per pair | Executable code bytes | Median CPU ms |
| --- | ---: | ---: | ---: |
| Two nested leaves | 40 | 580 | 8.894 |
| Two flat fields | 24 | 576 | 6.900 |

Choose the flat representation for two leaf fields. The outer error
and variant take six bytes. Two one-byte tags fill the rest of the
first word. Each field keeps a full machine word. Plain scalar results
still occupy 16 bytes. The timings apply to this C loop only.

A result that can carry a two-field failure uses the wider layout.
A catch can remove the only such failure. The [nested catch](../../tests/programs/paired-catch.alu)
checks the resulting conversion on success and on each failure.
Run `cargo test --locked paired_errors` for the interpreter, native
code under sanitizers, allocator failures and cached edits.

## Owned values on the error path

Run `cargo build --locked` and `python3 docs/research/pilot/owned_errors.py`
on arm64 macOS. The [probe](pilot/owned_errors.py) measures the C types
emitted for [finish-owned.alu](../../tests/programs/finish-owned.alu).
It stores a four-byte buffer and a cleanup offset of `SIZE_MAX` together,
then checks the address, length, capacity and offset.

| Result | Bytes | Offset of second payload |
| --- | ---: | ---: |
| Scalar with a leaf error | 16 | None |
| Scalar with a pair of errors | 24 | 16 |
| Buffer with a pair of ordinary errors | 32 | 16 |
| Buffer with an owned cleanup error | 40 | 32 |

The 32-byte layout places the second payload over the buffer length.
That works when the caller can receive either the buffer or the error
pair. `FinishError.Cleanup` needs the length and the error offset
at the same time. Use the extra word only when a member of the error
set can hold an owner. The compiler tracks the allocator identity
without adding a field to the native result.

## Owned structs in cleanup failures

The same probe emits [finish-record.alu](../../tests/programs/finish-record.alu).
Its `Package` is a remainder with a count and a buffer. On arm64 macOS
the package takes 32 bytes. A result containing the package or a pair
of ordinary errors takes 40 bytes. In that layout the second error word
starts at byte 16, where the buffer address lives on success.

A cleanup failure needs both. The compiler emits a separate 48-byte
result with the second word at byte 40. The probe writes `SIZE_MAX`
there and checks the count, address, length, capacity and offset.
Both layouts occur in one program. The work function returns the
40-byte result and the call to `finish` returns the 48-byte result.

## Nested scalar causes

Run `python3 docs/research/pilot/nested_causes.py` on arm64 macOS.
The [model](pilot/nested_causes.py) pairs two failures and recovers
each one separately. Two million iterations vary the error tags,
payload variants and scalar union members. Each iteration checks
both original payloads near `SIZE_MAX`. Apple Clang 21.0.0 compiled
both layouts at `-O2`. Ten runs alternate their order.

| Header | Scalar result bytes | Two-field result bytes | Code bytes | Median CPU ms |
| --- | ---: | ---: | ---: | ---: |
| 16-bit nested variants and one byte per member | 24 | 32 | 908 | 11.957 |
| 8-bit nested variants and four bits per member | 16 | 24 | 912 | 6.561 |

Use the compact layout. It keeps both result sizes unchanged and
took less time in this loop. These timings include assertions.
The outer variant still has 16 bits. Each nested variant uses one
byte and reserves zero for a fieldless error. Each of the eight
scalar types fits in four bits. The compiler rejects a nested enum
with a payload variant after position 255. Widening the layout would
lift this restriction at the cost of eight bytes on every result.

The [compiler test](../../tests/native_grep.rs) exercises positions
255 and 256. Run `cargo test --locked nested_cause` and repeat the
[owned result probe](pilot/owned_errors.py) to check that the new
header leaves the buffer and record offsets unchanged.

## Files in cleanup failures

Run `cargo build --locked` and `python3 docs/research/pilot/owned_errors.py`.
On arm64 macOS the generated file handle occupied 24 bytes. An ordinary
open result took 32 bytes. Its second error word starts at byte 16,
where a successful open keeps the append callback.

A [cleanup failure](../adr/0018-finish.md#keeping-a-file-after-another-operation-fails)
can carry both values. Use the 40-byte layout only for a result that
can return the file inside an error. The second word starts at byte 32.
The probe stores `SIZE_MAX` there and calls both the append and close
callbacks with the original context.

## Retry handles in cleanup errors

Run `cargo build --locked` and `python3 docs/research/pilot/owned_errors.py`.
On arm64 macOS the [direct construction test](../../tests/programs/finish-recovery-direct.alu)
uses a 32-byte ticket. The close result takes 48 bytes and an independent
scalar work result takes 16. The combined result takes 56 bytes.
It shares one eight-byte header and keeps the work value at offset 8,
the close reason at 16 and the ticket at 24. The probe reads all three
after storing two different full-width values and the original buffer.

Keep the separate words for the work value and reason. A union of the
ticket with either word would corrupt a live field on double failure.
Only results whose error can contain a retry handle need this layout.

## Two owners in one error

Run `cargo build --locked` and `python3 docs/research/pilot/owned_errors.py`.
On arm64 macOS the [snapshot](../../tests/programs/finish-recovery-buffer.alu)
and close results occupy 80 bytes separately. The combined result
occupies 72. Its 24-byte buffer starts at offset 8, the close reason
at 32 and the 32-byte ticket at 40. The probe checks the two distinct
data addresses, lengths and capacities after storing `SIZE_MAX` in
the reason.

Keep the storage header and ticket separate. A failed close can
return both. The work error and the successful buffer can share
space because only one is present. The scalar case still uses 56 bytes.

## Alternative owners

Run `cargo build --locked` and `python3 docs/research/pilot/owned_errors.py`.
For [Store.detach](../../tests/programs/recovery-storage.alu) on arm64
macOS, a separate slot for the returned buffer would take the result
from 40 to 64 bytes. The buffer and store cannot both be live in this
result. A C union keeps the result at 40 bytes, the same size as the
scalar version. The probe checks the two alternatives separately.
The existing error tag selects the active member.
