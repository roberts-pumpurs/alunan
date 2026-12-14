# 0001. Check which services a function can use

Status: Accepted

## Problem

A grep matcher should work on the bytes it receives. If a helper starts
writing debugging output, the compiler should show where the matcher broke
that promise, even when the helper lives in a different file.

## Decision

Include the services a function may request in its type.
[Declare effects explicitly](0007-explicit-effects.md) on public and
private functions. Programmers can define their own effects and handlers.
For example, grep can define `Output` in Alunan and choose a different
handler for each test.

```text
effect Output {
    fn line(bytes: Bytes) -> Result<Unit, WriteError>
}

fn matches(line: Bytes, pattern: Bytes) -> Bool {
    contains(line, pattern)
}

fn report(line: Bytes, pattern: Bytes) -> Result<Unit, WriteError> needs Output {
    if matches(line, pattern) {
        Output.line(line)
    } else {
        Ok(())
    }
}
```

`Bytes` stands for a shared reference to a byte slice. In this example, `contains`
checks for a literal substring. The signature of `matches` promises that it
needs no services. Calling `report` requires access to output even on inputs
where it writes nothing. The type describes what can happen on any path.

A handler supplies an implementation of a service for a block of code.
For example, a test can force a write failure without touching the terminal.

```text
handler BrokenPipe implements Output {
    fn line(bytes: Bytes) -> Result<Unit, WriteError> {
        Err(WriteError.BrokenPipe)
    }
}

let result = handle report("bark", "ark") with BrokenPipe
assert(result == Err(WriteError.BrokenPipe))
```

The handler satisfies the request for `Output`. The caller takes on any
effects the handler itself requires. A terminal handler needs system I/O.
The test handler above needs no services. The example uses the
[error model](0009-recoverable-errors.md).

## First checks

| Program | Expected outcome |
| --- | --- |
| Call `matches("bark", "ark")` | Return `true` without requesting a service. |
| Call `report` in a function that declares no effects | Reject the call even if the test data never matches. |
| Have `matches` call a helper named `debug` that writes a line | Identify `matches`, its call to `debug` and the missing `Output` effect. |
| Run `report` with an in-memory handler | Check the bytes without using the terminal. |
| Install a handler that calls the operating system | Require the handler's I/O effect at the installation site. |
| Have the handler return a write error | Return that error to the caller. |

## Prototype scope

For the first experiment, use handlers that return one answer like an
ordinary function. The `report` example assumes a writer that cannot
[suspend](0005-suspension.md).
[Koka's function operations](https://koka-lang.github.io/koka/doc/book.html#sec-opfun)
show how a compiler can implement such handlers with a direct call.

Whether a handler can save or replay the rest of the computation remains open.
[Unison handlers](https://www.unison-lang.org/docs/language-reference/abilities-and-ability-handlers/)
can do both. A scheduler could
suspend the search during a write. If another task refills the buffer in
the meantime, a saved view of the line may refer to different bytes. Before
allowing suspension, decide who keeps the buffer alive and prevents reuse.

## What happens when the caller supplies a function?

Alunan supports *effect polymorphism*. A function can be generic over the
effects of its callback. Suppose `scan` reads lines into a caller-provided
buffer and returns `LineTooLong` if a line will not fit. It calls a function
for each matching line. We want to write the loop once and preserve each
callback's effects.

```text
fn scan<E>(buffer: &mut Buffer, pattern: Bytes, onMatch: fn(Bytes, LineNumber) needs E)
    -> Result<Unit, ScanError> needs Input, Diverge, E
```

| Callback | What the caller of `scan` needs |
| --- | --- |
| Count each match in a local integer | `Input, Diverge` |
| Print each match to a fixed writer | `Input, Diverge, Output` |
| Copy each match into a growing list | `Input, Diverge` and [allocation](0004-allocation.md) |

The stream can [continue indefinitely](0045-termination.md). The checker
adds the callback's effects through `E` at each call. If the caller
declares only `Input, Diverge`, the checker accepts the counter and
rejects the printer. An effect can also take a [type parameter](0006-traits-and-effects.md),
just as a Rust trait can.
