# 0017. Allow explicit union types

Status: Accepted

## Context

Can a read error reach the caller of `scan` unchanged? Search for
`ReadError`, then follow the names of the unions that include it.
At each `?`, check the nearest [`attempt`](0016-typed-blocks.md) or
the function signature. A search for `ReadError` alone misses callers
that name only the union.

## Decision

Write `A | B` for a value that holds one member at a time. Unions work
anywhere a type is allowed, including outside error handling.

```text
type Number = Int | Float
type LineError = ReadError | ParseError
type ScanError = LineError | WriteError
```

The compiler flattens nested unions and counts each type once.
`LineError | ReadError` still has two members. A match must cover
every member. Adding a third member makes a match that handles only
the original two fail to compile.

Write the union in a type declaration or annotation. The compiler can
reuse a declared union, but it never invents one to reconcile unrelated
branch types. Use a named enum when two cases have the same payload type
and the caller needs to tell them apart.

## Widening at `?`

```text
fn scan() -> Result<Unit, ScanError> needs Input, Output {
    let count = readCount()?
    Output.printCount(count)?
    Ok(())
}
```

Suppose `readCount` returns `Result<Int, LineError>` and
`Output.printCount` returns `Result<Unit, WriteError>`. The first `?`
checks both `ReadError` and `ParseError` against `ScanError`. The second
checks `WriteError`. All three belong to `ScanError`.

This is widening. The destination allows more types, and the error keeps
its original type and payload. The compiler checks every possible error
at the call site. It never picks a conversion or skips an inner `attempt`
to find a wider type. Use [`mapErr`](0009-recoverable-errors.md) to
wrap an error in an enum or change its meaning.

`ReadError | CloseError` can report either failure. If reading and closing
both fail, the caller needs
[`FinishError.Both` to carry both errors](0018-finish.md).

## Checks for the prototype

1. Match `Number` with only an `Int` case. Report the missing `Float`.
2. Make `readCount` fail with a parse error at byte 17. Return that same
   error with offset 17 and make no output call.
3. Remove `ParseError` from the destination by declaring the return type
   as `Result<Unit, ReadError | WriteError>`. Reject `readCount()?` and
   name the missing `ParseError`, even on inputs that always parse.
4. Reject propagation of `LineError` into `ReadError` alone. Accept
   `ReadError` into `LineError`.

## Scalar values outside errors

In [scalar-union.alu](../../tests/programs/scalar-union.alu), search
for `token: Token`. The two aliases `Flag` and `Count` contribute three
members. The repeated `Bool` and `u8` entries add no cases. A match
must still cover `Unit` and `Int`. The number 1 has a different tag
when passed as an `Int` and as a `usize`. An unannotated decimal
literal defaults to `usize` when the destination admits both.

An existing union moves with `move`. Use `copy` to duplicate a union
of scalars and `match &choice` to inspect its current member. A
type pattern such as `n: Count` binds a scalar. To take a union field,
split its struct. A declared destination can accept any subset of its
members. The tag and payload survive widening. A union with only one
distinct member reduces to that member.

Run `cargo test --locked scalar_union`. The tests check all 961 ordered
pairs of nonempty subsets of the original five types. They also exercise the
largest `Int` and `usize`, an [omitted member](../../tests/programs/scalar-union-missing.alu)
and a changed alias in a cached build. A separate check compares
set inclusion with match coverage for all 261,121 ordered pairs over
nine scalar types, including [i64](0117-signed-record-results.md).
Unions with views, owners or a mix of scalars and
errors remain open.

### Representation experiment

Run `python3 docs/research/pilot/scalar_unions.py` on arm64 macOS.
Apple Clang 21.0.0 compiled both versions at `-O2`. Each checked 512
input combinations, then made and widened 4,194,304 values in four
passes over an array. The script alternates run order and checks
the sum of the tags and payloads.

| Members | Payload | Bytes per element | Machine code bytes | Median CPU time over 12 runs |
| --- | --- | ---: | ---: | ---: |
| Bool, u8 | Word | 16 | 700 | 6.719 ms |
| Bool, u8 | Byte | 2 | 724 | 6.192 ms |
| Bool, u8, u32 | Word | 16 | 1,156 | 6.756 ms |
| Bool, u8, u32 | 32 bits | 8 | 1,124 | 6.513 ms |

Use a one-byte tag. Choose the smallest payload that holds every
member. The two narrower arrays save 14 MiB and 8 MiB respectively.
The second workload cycles through all three tags and checks seven
boundary counts, including 2,147,483,648 and 4,294,967,295. It uses
the same array length and pass count as the first workload.

These measurements cover a C model. Run `cargo test --locked scalar_union`
to check the generated layouts. In [union-width.alu](../../tests/programs/union-width.alu),
follow `extend` and `widen`. The tag stays the same as the payload
grows. The struct with one `Small` field occupies eight bytes.
[Dropping the count case](../../tests/programs/union-width-narrow.alu)
requires a match.

### Keeping a Float through a match

Does `choose(1.0)` select the integer case? Search for `choose` and
`inspect` in [float-union.alu](../../tests/programs/float-union.alu).
The literal has type `Float`. Widening preserves its tag and all 64
bits. A match with [only the integer case](../../tests/programs/float-union-missing.alu)
reports the missing `Float` arm.

The prototype uses binary64. Write a finite decimal with digits on
both sides of the point or use an exponent such as `1e-3`. Addition,
subtraction and comparisons require two operands of the same type.
Arithmetic can produce infinities and NaNs. The proof checker treats
each floating comparison as unknown. Comparing the bits as integers
would make `-0.0 == 0.0` appear false and could hide an unsafe read.

Run `cargo test --locked float_union` for widening, `?`, cleanup,
signed zero, NaN and edits to types and exponents. The native backend
uses `double` for arithmetic and copies the bits into tagged payloads.

Run `python3 docs/research/pilot/float_union.py` to compare C layouts
with Apple Clang 21 at `-O2` on arm64 macOS. The precision check starts
at 16,777,216. Each timed run writes and reads 1,048,576 values four
times. The script alternates run order over 12 samples per layout.

| Float payload | Bytes per Number | Exact integers of 8,192 | Machine code bytes | Median CPU time |
| --- | ---: | ---: | ---: | ---: |
| binary32 | 16 | 4,096 | 680 | 6.367 ms |
| binary64 | 16 | 8,192 | 672 | 6.242 ms |

The `Int` member already needs a full word. Choose binary64 for the
extra precision at the same size. In the first C model a conditional
expression converted the integer arm to binary32 before returning
a double. The integer assertion caught the rounding. Separate returns
preserve the chosen member.

### Preserving a parse offset

In [parse-offset.alu](../../tests/programs/parse-offset.alu), search
for `Invalid(i)`, `readCount(raw)?` and `Invalid(at)`. The first
unexpected byte in `b"11111111111111111x"` has offset 17. The
question mark forwards that offset to the caller of `scan` before
the write. The next failing input has offset zero. Only the valid
line produces output.

The enum can mix fieldless cases with cases that carry one scalar.
The native result already has room for a variant number and a word.
The arithmetic checker treats a recovered offset as an ordinary
count. Prove the bound before using it to read another slice.

Run `cargo test --locked scalar_error`. The tests cover [all nine
scalars](../../tests/programs/scalar-error.alu) and a [narrower
destination](../../tests/programs/parse-offset-missing.alu) that
rejects the call even though the helper always returns `Ok(1)`.

### A union inside Ok

In [union-result.alu](../../tests/programs/union-result.alu), `read`
can return `true` or `1u8`. Both payloads have the same bits.
Follow `Issue.Read`, `Ok(move token)` and the match on `value`.
Only a read failure calls the error constructor. On success the
caller still knows which member it received, even after widening
`Token` to `Value` and passing through another `?`.

The native result header has a variant number for errors. On success
that slot holds the union tag. This keeps the ordinary result at 16
bytes and the result with a two-field error at 24 bytes. Run
`cargo test --locked union_result` for both layouts, a shared match
followed by a move, a new member and an [invalid narrowing](../../tests/programs/union-result-narrow.alu).
