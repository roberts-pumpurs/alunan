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

For fallible work, a typed block can give [`?`](0009-recoverable-errors.md)
a local destination. The block produces a `Result` that the enclosing
function can inspect or return after cleanup. The spelling of this
local boundary is still under discussion.

## Proposed spelling for a local error boundary

Use `attempt -> Result<T, E>` when the block should receive early errors.
The keyword marks where propagation stops. The type names both outcomes.

```text
fn hasMatches(mut buf: Buffer) -> Result<Bool, ScanError> needs Input {
    let found = attempt -> Result<Bool, ScanError> {
        let count = countMatches(&mut buf)?
        Ok(count > 0)
    }

    Buffer.free(move buf)
    return move found
}
```

Does a failed scan skip `Buffer.free`? Search for `attempt` and follow the
block to its closing brace. If the scan returns `Err(e)`, the block skips
the comparison and gives `found` the value `Err(e)`. Both paths reach the
same explicit release. The block introduces no cleanup of its own.

Only `?` gets a new destination. An explicit `return` still exits the
function. In this example the compiler would reject a `return` inside the
block that bypasses `Buffer.free`.

The arrow alone states a type. Under this proposal, placing a call inside
an ordinary block, adding a variable annotation or passing the block as
an argument cannot redirect `?`. Requiring the extra word gives a reader
one search term for every local error boundary, including those nested
in functions that also return `Result`.

## Checks for the proposed spelling

1. Return zero matches, then three matches. Expect `Ok(false)` and
   `Ok(true)` respectively. Release the buffer once in each run.
2. Inject a scan failure. Return the original error and release the buffer
   once. Remove `attempt` and reject the early exit that would
   [skip the release](0014-explicit-cleanup.md).
3. Nest an `if` inside two attempts. A failed `?` exits the inner attempt.
   The outer block receives the result and can continue.
4. Change the scan error to `ReadError`. Require an explicit conversion
   to `ScanError` at the inner `?`, even if the outer function accepts
   `ReadError`.
5. Return the bare comparison instead of `Ok(count > 0)`. Report that
   the block expects `Result<Bool, ScanError>` and received `Bool`.
