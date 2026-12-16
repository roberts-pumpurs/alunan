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
and a changed alias in a cached build. Unions of floats, views, owned
values and mixed scalar and error members remain open.

### Representation experiment

Run `python3 docs/research/pilot/scalar_unions.py` on arm64 macOS.
Apple Clang 21.0.0 compiled both versions at `-O2`. Each checked 512
input combinations, then made and widened 4,194,304 values in four
passes over an array. The script alternates run order and checks
the sum of the tags and payloads.

| Layout for Bool or u8 | Bytes per element | Machine code bytes | Median CPU time over 12 runs |
| --- | ---: | ---: | ---: |
| Word payload | 16 | 700 | 6.206 ms |
| Byte payload | 2 | 720 | 5.709 ms |

Use a byte for each tag and a byte for the payload when every member
fits. That saves 14 MiB in this array for 20 extra bytes of machine
code in the model. Widening into a union with `u32`, `u64`, `usize` or `Int` copies
the tag and extends the payload to a full word. This experiment measures
a C model. The native compiler test checks both emitted sizes.
