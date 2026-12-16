# 0016. Give block expressions an explicit result type

Status: Accepted

## Decision

Allow a block expression to declare the type of the value it produces.
The compiler checks the block's final expression against that type.
Use the same return arrow as a function signature.

```text
let found = -> Bool {
    let count = matchesIn(line, pattern)
    count > 0
}
```

## Local error boundaries

Write `attempt -> Result<T, E> { ... }` to give [`?`](0009-recoverable-errors.md)
a local destination. Both the keyword and the result type are required.
Write `Ok(value)` to produce a success. The compiler never wraps a bare
value in `Ok` automatically.

On a returned `Err`, `?` exits the nearest enclosing `attempt` in the
current function. Without one, it returns the error from the function.
A [forwarded raise or panic](0050-explicit-propagation.md) crosses
`attempt` on its way to the matching handler. Run [`errdefer`](0051-error-cleanup.md)
releases for each body that exits in failure.

```text
fn hasMatches<A>(mut buf: Buffer<A>, alloc: &mut Allocator<A>)
    -> Result<Bool, ScanError> needs Input, Free<A> {
    let found = attempt -> Result<Bool, ScanError> {
        let count = countMatches(&mut buf)?
        Ok(count > 0)
    }

    Buffer.free(move buf, alloc)
    return move found
}
```

Does a failed scan skip `Buffer.free`? Search for `attempt` and follow the
block to its closing brace. If the scan returns `Err(e)`, the block skips
the comparison and gives `found` the value `Err(e)`. Both paths reach the
same explicit release. The block introduces no cleanup of its own.

Only `?` on a `Result` gets a new destination. An explicit `return` still exits the
function. In this example the compiler would reject a `return` inside the
block that bypasses `Buffer.free`.

The arrow alone states a type. Placing a call inside
an ordinary block, adding a variable annotation or passing the block as
an argument cannot redirect `?`. Requiring the extra word gives a reader
one search term for every local error boundary, including those nested
in functions that also return `Result`.

## Checks for the prototype

1. Return zero matches, then three matches. Expect `Ok(false)` and
   `Ok(true)` respectively. Release the buffer once in each run.
2. Inject a scan failure. Return the original error and release the buffer
   once. Remove `attempt` and reject the early exit that would
   [skip the release](0014-explicit-cleanup.md).
3. Nest an `if` inside two attempts. A failed `?` exits the inner attempt.
   The outer block receives the result and can continue.
4. Change the scan error to `ReadError`. If the inner `ScanError` excludes
   `ReadError`, reject the bare `?` even if the outer function accepts it.
   Change the inner error type to [`ReadError | ParseError`](0017-union-types.md)
   and accept the same `?` without a conversion.
5. Return the bare comparison instead of `Ok(count > 0)`. Report that
   the block expects `Result<Bool, ScanError>` and received `Bool`.
6. Reject `attempt { ... }` even when the variable receiving the result
   has a type annotation. The block must declare its own result type.

## Conditional initializers

Does the failed write in [send](../../tests/programs/typed-initializer.alu)
skip the release? Search for `let status:` and `(move status)?`. The
annotation tells both arms what to produce. Only the question mark
returns the error. The earlier `defer` frees the selected buffer on
either exit. The other branch constructs an empty buffer without an
allocation request.

An `if` with an `else` can also supply the final value of a typed
block or an `attempt`. Each arm that reaches the end supplies a
value of the declared type. An arm without a tail supplies `Unit`.
A `return` exits the function. Inside the example's `attempt`, a
failed `getByte` exits just that block.

Run `cargo test --locked typed_initializer`. The tests cover the
largest `u32`, both members of `Int | Float`, a refined count,
allocation and write failures. The [wrong arm](../../tests/programs/typed-initializer-wrong.alu)
reports `Bool` at the offending expression.
