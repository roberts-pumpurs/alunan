# 0006. Keep traits and effects separate

Status: Accepted

## Context

Grep needs to choose a matching algorithm and a destination for matches.
A caller can pass a literal matcher as a value. A test can capture the
results without passing a writer through every helper in the search loop.

## Decision

Use a trait to describe operations a type supports. Use an effect to
describe operations a computation can request from a handler. Let effects
take type parameters.

```text
trait Matcher {
    fn matches(&self, line: Bytes) -> Bool
}

effect Emit<T> {
    fn emit(value: T)
}

fn check<M: Matcher>(matcher: &M, line: Bytes, number: LineNumber)
    needs Emit<LineNumber> {
    if matcher.matches(line) {
        Emit.emit(move number)
    }
}
```

In this pseudocode, `LineNumber` is a struct wrapping an integer.
The type of `matcher` determines how to check the line.
The enclosing handler determines what happens to a matching line number.
A test can swap a counter for a handler that checks the exact sequence of
line numbers while keeping the same matcher.

The type parameter in `Emit<T>` tells the handler what kind of value it
receives. The effect parameter in [`scan<E>`](0001-typed-effects.md) tells
the caller which effects a callback may use. A callback that emits line
numbers gives `E` the value `Emit<LineNumber>`.

## Consequences

Separate constructs let the compiler explain which choice failed. A single
interface construct would need a rule to decide whether to look for an
implementation on a type or a handler in the surrounding code.

| Change to the example | Expected result |
| --- | --- |
| Pass a value whose type lacks `Matcher` | Reject the argument and identify the missing trait implementation. |
| Call `check` in a pure test with only an `Emit<Bytes>` handler | Report the missing `Emit<LineNumber>` handler. |
| Supply an `Emit<LineNumber>` handler that compares each number with a fixed expected sequence | Accept the test without terminal I/O. |

This decision leaves the syntax and dispatch strategy open.
