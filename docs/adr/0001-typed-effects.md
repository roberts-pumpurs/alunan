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
The [runnable matcher](../../examples/line.alu) defines
`Output` and chooses a handler in `visit`.

Can a call to `report` write to the terminal? Start with this search.

```sh
rg -n 'effect Output|implements Output|needs |handle |Output\.line|Stdout\.line' examples/line.alu
```

```alunan
effect Output {
    fn line(bytes: Bytes) -> Result<Unit, WriteError>;
}

handler Terminal implements Output {
    fn line(bytes: Bytes) -> Result<Unit, WriteError> needs Stdout {
        Stdout.line(bytes)
    }
}

handler BrokenPipe implements Output {
    fn line(bytes: Bytes) -> Result<Unit, WriteError> {
        Err(WriteError.BrokenPipe)
    }
}

fn visit(pattern: Bytes, line: Bytes) -> Result<Bool, WriteError> needs Stdout {
    handle report(line, pattern) with Terminal
}
```

The signature of `report` says `needs Output`. Follow `with Terminal`
to its `line` method. The method requests the host's `Stdout` service.
The caller must declare that requirement even if no input matches.
Change `with Terminal` to `with BrokenPipe` and remove `needs Stdout`
from `visit`. A match now returns a [write error](0009-recoverable-errors.md)
without calling the host. A miss returns `Ok(false)` in both versions.

### What the compiler checks

Each effect lists its operations. Each handler implements every operation
once, with matching parameter types in order and the same result type.
Parameter names and method order can differ. The implementation declares
its own `needs`. Check the method body like any other function.

`handle expression with H` supplies the nearest implementation of one
effect throughout that expression, including calls made by helpers.
The expression keeps its result type. The caller must supply the
ordinary service requirements of every method in `H` at the installation site. An outer
handler can supply another user-defined effect. The method itself uses
the handlers visible where `H` was installed, before that installation.
This lets a method forward a request to an outer implementation.
[Allocation](0004-allocation.md) and host writes stay visible.

The [resolver](../../src/adr_0036_compiler_architecture/resolve.rs)
assigns operation positions in declaration order. The
[effect checker](../../src/adr_0007_explicit_effects.rs) binds a request
to a local handler or a position in the caller's `needs` list.
The [interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
follows those positions through call frames. No runtime name lookup
or process-wide handler registry is needed.

### Which requests can skip the next statement?

```sh
rg -n 'needs|Verify.check|with |fn check' tests/programs/handler-exits.alu
```

The operation declares `needs Panic, Raise<Issue>`. Each implementation
must declare the same control effects, in either order. Otherwise changing
the installed handler could introduce a path around a caller's release.
A method that recovers internally can implement an operation without
those effects. Keep ordinary services such as `Stdout` on the method.

In [the validator](../../tests/programs/handler-exits.alu), the `?` on
`Verify.check(n)?` forwards both exits past the local `attempt`.
Follow `with Forward` to the outer `Strict` handler. The caller catches
each exit separately. When an operation can also return an error,
[catch it first](../../tests/programs/handler-mixed.alu) to distinguish
a returned error from a raised one with the same payload.

The compiler checks every method of each installed handler reachable
from the catch, including providers used by forwarding methods.
It rejects writable captures, output and unknown providers. This can
reject a read-only request if a different method can write. Install a
known read-only handler around the catch or recover inside the method.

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

The [first implementation](../../src/adr_0001_typed_effects/mod.rs)
supports named handlers that return once. A handler can
[borrow caller state](0063-stateful-handlers.md) for one expression.
`Stdout.line` is the host write operation.
`Stdout` and `Alloc` are reserved. Neither can be implemented in source.
The [tests](../../src/adr_0001_typed_effects/tests.rs) cover method
signatures, forwarding, nested scopes and errors. The termination check
conservatively treats installing a handler as a possible call to each
of its methods.

[Koka's function operations](https://koka-lang.github.io/koka/doc/book.html#sec-opfun)
show how a compiler can implement such handlers with a direct call.

Whether a handler can save or replay the rest of the computation remains open.
[Unison handlers](https://www.unison-lang.org/docs/language-reference/abilities-and-ability-handlers/)
can do both. A scheduler could
suspend the search during a write. If another task refills the buffer in
the meantime, a saved view of the line may refer to different bytes. Before
allowing suspension, decide who keeps the buffer alive and prevents reuse.

## What happens when the caller supplies a function?

The design also calls for *effect polymorphism*. A function can be generic over the
effects of its callback. Suppose `scan` reads lines into a caller-provided
buffer and returns `LineTooLong` if a line will not fit. It calls a function
for each matching line. We want to write the loop once and preserve each
callback's effects.

```text
fn scan<E>(buffer: &mut Buffer, pattern: Bytes, onMatch: fn(Bytes, LineNumber) needs E)
    -> Result<Unit, ScanError> needs Input, Stall, E
```

| Callback | What the caller of `scan` needs |
| --- | --- |
| Count each match in a local integer | `Input, Stall` |
| Print each match to a fixed writer | `Input, Stall, Output` |
| Copy each match into a growing list | `Input, Stall` and [allocation](0004-allocation.md) |

The stream can [continue indefinitely](0045-termination.md). The checker
adds the callback's effects through `E` at each call. If the caller
declares only `Input, Stall`, the checker accepts the counter and
rejects the printer. An effect can also take a [type parameter](0006-traits-and-effects.md),
just as a Rust trait can.

## Named callbacks in the compiler

Can `visit` write a line? Search the [callback example](../../tests/programs/callback.alu).

```sh
rg -n 'fn (visit|forward)|needs [EF]|forward\(|Display.show|with Terminal' tests/programs/callback.alu
```

The `onMatch` parameter has type `fn(Bytes, usize) needs E`. Omitting the
return type here means `Unit`. Follow `forward` to its callers. Passing
`ignore` supplies an empty set for `E`. Passing `print` requires `Display`
at that call. The enclosing `Terminal` implementation requires `Stdout`.
A search for `Stdout` alone misses the generic calls.

The [resolver](../../src/adr_0036_compiler_architecture/resolve/callbacks.rs)
uses the same typed operation interface for callbacks with identical
parameters, return dependencies and results. The [caller](../../src/adr_0036_compiler_architecture/lower/callbacks.rs)
supplies the named function and the handlers for its requirements.
Forwarding the callback preserves those handlers. Neither engine needs
a heap allocation for a callback. The compiler currently accepts named
functions and forwarded callback parameters. It does not accept closure
expressions or a generic function as the callback value.
