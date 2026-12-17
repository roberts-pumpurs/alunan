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

## Parameterized effects in the compiler

Search for `needs Emit` and `implements Emit` in the
[two-handler program](../../tests/programs/emit.alu). The checker
resolves `Count` to `usize`, so both spellings select the same
interface. The `Bytes` handler receives the line. The counter checks
the order of two numbers, including a request made through a callback.

Use `Emit.emit(value)` when the declared effects and installed handlers
supply one distinct `Emit` type. With more than one, write
`Emit<usize>.emit(value)`. Nesting handlers for the same type still
selects the innermost handler. This rule lets a reader identify the
handler without inferring the type of the argument expression.

The compiler currently substitutes one type parameter in direct
operation inputs and results. Each distinct application gets a typed
handler interface. The generated code passes no type tag. An operation
returning borrowed data keeps its source loans through the handler.
See [Echo](../../tests/programs/echo-text.alu).

Run `cargo test --locked matcher_and_emit` for both engines and the
[wrong handler](../../tests/programs/emit-wrong.alu). The tests also
compare clean and cached results after changing an effect argument.

## Trait calls in the compiler

Search for `impl Matcher for` in the
[executable example](../../tests/programs/matcher.alu). The two types
have identical fields. Their methods test opposite ends of the line.
The helper `visit` forwards a shared receiver to `check`. The bound
allows `matcher.matches(line)` and hides the concrete field. At the
call site, `&a` supplies the type that selects the implementation.
The handler at `handle run()` checks the sequence of matching numbers.

The checker verifies a generic body even if no type implements its
bound. Every concrete call names an implementation in the checked
graph. Run `target/debug/alunan dump-ir tests/programs/matcher.alu`
and search for `call Matcher<Prefix>` and `request Emit<LineNumber>`.
See the [dispatch experiment](../research/trait-dispatch.md) for the
cost of this choice.

A helper can take [multiple receivers](0084-trait-effect-bounds.md)
by shared or exclusive borrow. Methods can return a scalar, a scalar
union, a [plain struct or a fieldless enum](0163-trait-values.md).
A `Result` can carry any of these on success.
A concrete receiver can call a method directly if only one visible
implemented trait defines it. The [borrowed matcher](../../tests/programs/matcher-view.alu)
exercises both call forms. [Policy traits](0035-library-policies.md)
can require associated byte constants.

## Effects on trait methods

To find what `out.report(line)` can do, search for `trait Reporter`
in [the reporting program](../../tests/programs/trait-effect.alu).
It declares `needs Audit, Emit<Bytes>`. Check both permissions at
every call, including calls on a concrete receiver. A change to
the selected implementation cannot silently change its callers'
permissions. The same rule covers `Suspend` even if the current
implementation always returns immediately.

An implementation can use fewer services. Search for `impl Reporter`
to see which ones. `Prefix` declares them in reverse order. `Silent`
uses neither. The compiler passes each implementation only the
handlers it declares, in its own order. A method that requests
[an extra effect](../../tests/programs/trait-effect-extra.alu)
fails at the implementation with a reference to the trait declaration.

Run `cargo test --locked trait_effect`. A failed first write skips
the second report. Both engines count the attempts and preserve
the bytes written before failure.

## Choosing a handler by policy

In [the forwarding program](../../tests/programs/policy-effect.alu),
search for `relay<Audit>`. The alias `Posting<S>` expands to
`Publish<S>`. Following `send<S>` leads to `Publish<T>.send`.
The original type argument selects the handler that implements
`Publish<Audit>`. A second policy with the same prefix still needs
its own handler.

Run `cargo test --locked policy_effect`. If a helper needs both
`Publish<T>` and `Publish<Metrics>`, a call with `T = Metrics`
passes one provider. A call with `T = Audit` passes two. Both
execution paths use the same provider order. The compiler checks
forwarding in unused helpers and rejects [the wrong provider](../../tests/programs/policy-effect-wrong.alu)
at the call. A generic policy can select an effect whose operations
take ordinary values. Passing the policy itself as a value through
the operation still requires a concrete type.
