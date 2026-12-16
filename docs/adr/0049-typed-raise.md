# 0049. Let libraries raise a typed error to a matching handler

Status: Accepted

## Context

Can a bad pattern skip a buffer release? Can the same handler catch
a broken internal assumption? Search the example in this record and
compare it with [grep](../../examples/grep.alu).

```sh
rg -n 'Raise<|Raise\.raise|Catch<|Panic|checkPattern|Buffer.free' docs/adr/0049-typed-raise.md examples/grep.alu
```

Follow each call to its `needs` clause. Follow any effect parameter
to the callback or installed handler. Then find the nearest handler
for that error type. Search for `?` to find forwarding calls and
`Raise.raise` to find the original exit.

## Decision

Generalize [catchable panic](0048-panic-recovery.md) to a typed effect
`Raise<E>`. A library can define its own error type and raise a value of
that type. Keep [`Result<T, E>`](0009-recoverable-errors.md) for ordinary
fallible APIs, including the pilot's reads, writes and allocations.
[Abort](0047-abort.md) always ends the process and cannot be caught.

Use the existing [generic effect](0006-traits-and-effects.md) and
handler syntax for the experiment. The examples below use working
names. The compiler must understand that a raise transfers control.
A service operation returning `Never` alone cannot implement a catch.

```text
effect Raise<E> {
    fn raise(error: E) -> Never
}

enum PatternError {
    Empty,
    Newline,
}

fn checkLength(n: usize) -> Unit needs Raise<PatternError> {
    if n == 0 {
        Raise.raise(PatternError.Empty)
    }
}

fn checkPattern(bytes: Bytes) -> Unit needs Raise<PatternError> {
    checkLength(bytes.len())?
    if matches(bytes, b"\n") {
        Raise.raise(PatternError.Newline)
    }
}
```

Here `E` comes from the argument to `Raise.raise`. The two functions
must both declare `Raise<PatternError>`. On empty input, execution
skips the call to `matches`. The caller decides where to recover.

```text
let checked = handle checkPattern(bytes) with Catch<PatternError>
```

The handler produces `Result<Unit, PatternError>`. Both raised variants
reach it. A normal return produces `Ok(())`. No handler can resume
the failed call or replay the rest of the computation.

### What changes in the type

For a call returning `T`, catching `Raise<E>` gives `Result<T, E>`.
Remove only the handled effect. Preserve the remaining effects.

| Before `Catch<PatternError>` | After |
| --- | --- |
| `Unit needs Raise<PatternError>` | `Result<Unit, PatternError>` |
| `Bool needs Raise<PatternError>, Panic` | `Result<Bool, PatternError> needs Panic` |
| `Result<Bool, ReadError> needs Raise<PatternError>` | `Result<Result<Bool, ReadError>, PatternError>` |

Use the [effect identity rule](0006-traits-and-effects.md) to select
the nearest matching handler. A catch for `ReadError` cannot intercept
`PatternError`. [Union widening at `?`](0017-union-types.md) applies
after the catch produces a value. It never picks a handler.

Keep `Panic` and `CatchPanic` searchable for failed internal assumptions.
They use the same control and ownership rules. Keep their identities distinct. Replacing `panic(move info)` with
`Raise.raise(move info)` changes which handler receives the code.

### Who owns the buffer?

```text
type BuildError = OutOfMemory | PatternError

fn build<A>(alloc: &mut Allocator<A>)
    -> Result<Buffer<A>, BuildError> needs Alloc<A>, Free<A> {
    let buffer = makeBuffer(alloc)?
    let checked = handle checkPattern(buffer.bytes()) with Catch<PatternError>
    match move checked {
        Ok(()) => Ok(move buffer)
        Err(error) => {
            Buffer.free(move buffer, alloc)
            Err(move error)
        }
    }
}
```

The catch ends the borrow while `build` still owns `buffer`. Both arms
consume that owner. Moving the catch outside `build` would let a raise
skip the release. Reject that version even if an outer handler exists.
Likewise, replacing the match with `checked?` followed by `Ok(move buffer)`
would abandon the owner on a returned error.

Apply the same checks to every intervening function, callback and
installed handler. Start with error payloads that own no resources
and borrow no local data. Keep the [restrictions on mutable state](0048-panic-recovery.md#what-the-compiler-checks).
A caught raise neither undoes a move nor rolls back a write.

### Reading an exit

The [required `?`](0050-explicit-propagation.md) on `checkLength`
marks the call that can skip the next line. Follow `Raise<PatternError>`
to find its catch. Several helpers can share one catch without each
constructing a `Result`. [`errdefer`](0051-error-cleanup.md) lets
`build` name the release beside the allocation instead of matching
the result solely to free the buffer.

An [`attempt`](0016-typed-blocks.md) alone cannot catch a raise. In
`(handle checkPattern(bytes) with Catch<PatternError>)?`, the catch
produces a value first. Only the trailing `?` exits the nearest
`attempt` or returns from the function. No step schedules cleanup.

## Checks for the prototype

- Remove `Raise<PatternError>` from `checkPattern`. Report the call
  to `checkLength` and the direct raise. Reject an unhandled effect
  at the program entry point.
- Nest two matching catches. Deliver an empty pattern to the inner
  one. Replace it with a catch for a different error and verify that
  the outer handler receives the pattern error.
- Test allocation failure, validation failure and successful transfer.
  Move the catch outside `build` and report the skipped free. Repeat
  through a callback with a generic effect parameter.
- Compare generated code with the [tagged C experiment](../research/typed-raise.md).
  Preserve both a returned `Err` and a raised error when they have the
  same payload type. Never flatten nested outcomes implicitly.

## Runnable subset

[The classifier](../../tests/programs/raise-classify.alu) catches
`Raise<PatternError>` inside `Panic`. [The two-error program](../../tests/programs/raise.alu)
uses one `?` to forward two different typed raises in declaration-independent
order. [The owner](../../tests/programs/raise-owned.alu) keeps a buffer
during validation and releases it on failure.

The compiler currently requires a direct call under the catches.
It accepts up to two result layers including the function's normal
result. It checks all escaping effects against the catches before
generating code. It rejects a union as a catch selector. `Panic` and
`Raise<PanicInfo>` use separate catches even in one signature. A [named callback](../../tests/programs/callback-raise.alu) can forward
its raise. A [handler method](0001-typed-effects.md) can forward
the exit when its operation declares it.

## Two exits with the same code

Search [signal](../../tests/programs/info-exits.alu) for
`PanicInfo(7)`. Both calls deliver the same code. Follow the `?`
through the attempt and the callback to the two catches in `main`.
`panic` reaches `CatchPanic` and exits with status 1. `Raise.raise`
reaches `Catch<PanicInfo>` and exits with status 2. Neither exit
returns a local error to the attempt.

The interpreter distinguishes the exits until the catch. Native code
uses the existing variant field in a `PANIC_INFO` result. Zero denotes
panic and one denotes a typed raise. Only a catch that must distinguish
both possibilities tests this field. The result layout stays the same.

Run `cargo test --locked -- info_exits panic_and_raise`. The
[handler example](../../tests/programs/info-redirect.alu) catches each
code and sends it through the other effect. The new operation chooses
the destination. [Wrapping the caught error](../../tests/programs/info-wrapped.alu)
preserves code 255. [Omitting one catch](../../tests/programs/info-exits-missing.alu)
reports its name and the callee declaration.

## Exits through a trait method

Search for `trait Validate` in [the validator](../../tests/programs/trait-exit.alu).
Both `check` and `parse` can raise `Issue`. The implementation must
declare exactly the same control effects as the trait, in any order.
The rule matches [effect operations](0001-typed-effects.md). A caller
can tell which exits to handle before it knows the receiver type.

The marker on `r.check(n)?` forwards a panic or a raise out of the
attempt. The caller catches both. The call to `rule.parse` can also
return an ordinary error. Catch the raise first. A raised `Issue.Invalid`
gives status 4 and a returned `Issue.Invalid` gives status 5.

Run `cargo test --locked trait_exit`. The [second validator](../../tests/programs/trait-exit-handler.alu)
calls a handler inside the catch. The checker follows the installed
handler and rejects a mutable capture. Arguments still run outside
the catch. A missing [marker](../../tests/programs/trait-exit-bare.alu)
fails even if no type implements the trait.
