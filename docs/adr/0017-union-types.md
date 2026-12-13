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
[a case that carries both errors](0015-chained-cleanup.md#combining-two-results).

## Checks for the prototype

1. Match `Number` with only an `Int` case. Report the missing `Float`.
2. Make `readCount` fail with a parse error at byte 17. Return that same
   error with offset 17 and make no output call.
3. Remove `ParseError` from the destination by declaring the return type
   as `Result<Unit, ReadError | WriteError>`. Reject `readCount()?` and
   name the missing `ParseError`, even on inputs that always parse.
4. Reject propagation of `LineError` into `ReadError` alone. Accept
   `ReadError` into `LineError`.
