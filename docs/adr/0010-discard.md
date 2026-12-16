# 0010. Require an explicit discard for unused return values

Status: Accepted

## Context

Where does grep ignore a write failure? A bare call to a writer gives no
clue whether the author meant to ignore the result or forgot to check it.
The same mistake can lose a byte count or the answer to a match test.

## Decision

The compiler rejects a call whose non-`Unit` return value goes unused.
Write `discard` to ignore the value intentionally. A call that returns
`Unit` can stand alone. Returning a value to the caller counts as using it,
including when it is the final expression of a function.

`discard` evaluates its operand once. The call still requires its declared
effects. For example, `discard Output.line(line)` still requires `Output`.
The [explicit cleanup rule](0014-explicit-cleanup.md) also applies.
Reject `discard File.open(path)` because success would abandon an open file.

## How to read a discard

Suppose `writeLine` writes a complete line and returns the byte count as
`Result<Int, WriteError>`. Search for `discard` and check whether the
operand uses [`?`](0009-recoverable-errors.md). Follow the writer's
signature to see which value the caller gives up.

| Statement | Outcome |
| --- | --- |
| `matches(line, pattern)` | Reject the unused `Bool`. |
| `writeLine(line)` | Reject the unused `Result`. |
| `writeLine(line)?` | Reject the unused `Int` on success. |
| `discard writeLine(line)?` | Propagate a write error. Ignore only the byte count. |
| `discard writeLine(line)` | Ignore the whole result, including any write error. |
| `Output.line(line)?` | Accept the statement because [`Output.line`](0001-typed-effects.md) returns `Result<Unit, WriteError>`. |

This adds a keyword even when a caller only wants a side effect. In
exchange, a [text search](0008-source-readability.md) finds intentional
discards regardless of the return type.

## Check for the prototype

Use a writer that returns `Err(WriteError.BrokenPipe)`. Place a second write
after each of the two `discard` statements in separate tests. The version
with `?` must stop after one call. The other must attempt both writes.

## Discarding a count or an error

Search [explicit-discard.alu](../../tests/programs/explicit-discard.alu)
for `discard Writer.send`. The two first calls differ by one `?`.
The handler fails the first request with a broken pipe. With `?`,
the caller returns the failure after one request. Without it, the
caller attempts the second write. Its `?` propagates a second failure.

Run `cargo test --locked explicit_discard`. The test checks the request
count and output in both engines and injects a host write failure in
the native program. Removing `discard` leaves an unused count or an
unused result. Removing `needs Writer` still fails at the call.

An [owned pair](../../tests/programs/discard-pair.alu) must transfer
both values. A [close operation](../../tests/programs/discard-retry.alu)
returns `Unit` on success but transfers a retry handle on failure.
The compiler names the owner that would be lost in each case.
