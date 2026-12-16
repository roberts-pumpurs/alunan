# 0009. Return recoverable errors as values

Status: Accepted

## Context

Grep should stop printing when the output pipe closes. A reader should
be able to see which write can skip the rest of the function by
[reading the call site](0008-source-readability.md).

## Decision

Use Rust-style `Result<T, E>` for recoverable errors. The caller receives
either `Ok(value)` or `Err(error)`. It can inspect the result, return it
directly or apply `?` to it.

- On `Ok(value)`, the expression `result?` evaluates to `value` and execution continues.
- On `Err(error)`, `?` exits the nearest enclosing [local error boundary](0016-typed-blocks.md)
  with `Err(error)` unchanged. With no such block in the current function,
  it returns the error from that function.

```text
fn printPair(first: Bytes, second: Bytes) -> Result<Unit, WriteError> needs Output {
    Output.line(first)?
    Output.line(second)
}
```

The [output handler](0001-typed-effects.md) chooses where the bytes go.
The caller decides what to do with a failed write. A test handler can
return `Err(WriteError.BrokenPipe)` on its first call.

The first write yields `Unit` on success after `?`. If it returned a byte
count instead, the caller would have to use that count or
[discard it explicitly](0010-discard.md).

## What can a reader find?

Search for `WriteError` to find functions that can return that error by
name. In `printPair`, the question is whether grep attempts the second write
after the first fails. The `?` on the first call says it stops. The final
expression returns the second result directly.

Compare a function that keeps both results.

```text
fn tryBoth(first: Bytes, second: Bytes)
    -> (Result<Unit, WriteError>, Result<Unit, WriteError>) needs Output {
    let a = Output.line(first)
    let b = Output.line(second)
    (move a, move b)
}
```

With a handler that fails the first write and accepts the second, check
that `printPair` makes one call and returns `Err(WriteError.BrokenPipe)`.
Check that `tryBoth` makes two calls and returns
`(Err(WriteError.BrokenPipe), Ok(()))`.

## Alternatives

[Rust's `?`](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html)
and [Zig's `try`](https://ziglang.org/documentation/master/#try) both mark
an early return at the call site. Either approach lets a caller keep a
failure as a value. We chose `Result` and `?` for familiarity with Rust.

An [aborting effect](https://www.unison-lang.org/docs/language-reference/abilities-and-ability-handlers/)
could transfer control to a handler around the entire search. That gives
one place to stop several nested calls. With implicit propagation, a reader
would need to follow the called functions and find the handler to know
which lines a failure skips. A `fails` clause alone leaves that rule open.

[Typed raises](0049-typed-raise.md) allow a caller to choose a handler
for several nested calls. Keep the two paths separate. A returned
`Err` remains a value until the caller acts on it. A raise goes to
its matching handler. A local `attempt` alone cannot intercept it.
[ADR 0050](0050-explicit-propagation.md) requires a catch before
applying `?` when a call can both return a result and raise or panic.

## Converting errors explicitly

For `?` on a `Result`, the receiving block or function must accept the same error type
or a [union that includes every possible source error](0017-union-types.md).
The compiler never calls a conversion function for `?`.

An enum variant needs an explicit constructor. Here `mapErr` calls that
constructor on an error and leaves a success value alone.

```text
enum SearchError {
    Read(ReadError),
    Write(WriteError),
}

fn search() -> Result<Unit, SearchError> needs Input, Output {
    let line = Input.readLine().mapErr(SearchError.Read)?
    Output.line(line).mapErr(SearchError.Write)?
    Ok(())
}
```

Where does a broken pipe become a search error? Searching for
`SearchError.Write` leads to the write itself. An automatic conversion
would shorten the call but require the reader to look up which conversion
the compiler selected.

## Checks for the prototype

1. Accept `Output.line(first)?` in `printPair`. Both error types are `WriteError`.
2. Remove `.mapErr(SearchError.Write)` in `search`. Reject the bare `?` and
   report that the call returns `WriteError` while `search` expects `SearchError`.
3. Fail the read with `e`. Return `Err(SearchError.Read(e))` without attempting a write.
4. Read successfully and fail the write with `e`. Return `Err(SearchError.Write(e))`.

## Keeping both results

Run `cargo test --locked result_pairs`. In the [two-write program](../../tests/programs/try-both.alu),
each call starts with a fresh `FailFirst` counter. The handler returns
`WriteError.BrokenPipe` on request one and forwards later requests to
standard output. The program checks one request for `printPair` and two
for `tryBoth`. Only the line `two` reaches standard output.

A [second program](../../tests/programs/pair-values.alu) checks different
payloads in the two positions and exercises both failures. The compiler
accepts pairs of results containing scalars or scalar unions. It rejects a
[second move](../../tests/programs/pair-reuse.alu) of the same pair.
A caller can borrow each side before moving the pair. Pairs of owners
remain open.

## Checked error constructors

Run `cargo test --locked map_err`. The [search program](../../tests/programs/map-err.alu)
maps read, decoding and write errors separately. A failed read makes
zero writes. A failed write keeps its original error. The
[missing conversion](../../tests/programs/map-err-missing.alu) points
to `?` and shows both the source error and the destination result.

A constructor must accept the entire source error type. The compiler
accepts built-in errors, enums with [scalar payloads](0018-finish.md#keeping-a-payload-in-each-cause)
and [unions of those types](0018-finish.md#several-possible-failures-on-each-side). A [typed raise](../../tests/programs/map-err-raise.alu) can use
the same constructor. A [borrowed pattern](../../tests/programs/map-err-borrow.alu)
can inspect a UTF-8 failure and leave the result available for a later
move. A caller must own the error to return it by value.

A successful `getByte(data, i)` proves the index was in range at the
access. The checker used to look for the access immediately before
`?`. A conversion or a move broke that rule. The checker now records
the index and length at the access and uses them when the caller
extracts a successful byte. Changing `i` invalidates the conclusion
about its new value.

Run `cargo test --locked owned_results` for the
[allocation case](../../tests/programs/map-err-owner.alu).
The [native layout experiment](../research/error-layout.md) compares
two ways to preserve error payloads.

## Keeping union members in pairs and catches

Which failure reaches the outer catch? Search for `signal` and
`catchBoth` in [union-result-nested.alu](../../tests/programs/union-result-nested.alu).
A panic reaches the outer `Err`. A typed raise produces an inner
`Err`. On ordinary return, `true` and `1u8` still select different
match arms inside two successes.

Run `cargo test --locked union_result_nested`. The program borrows
both halves of a result pair, then moves the pair. Its two sides use
different union types and error layouts. The tests reject [putting a
union in a byte slot](../../tests/programs/union-result-nested-wrong.alu)
even when the current payload is a byte.
