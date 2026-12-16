# 0050. Mark calls that forward a typed raise with `?`

Status: Accepted

## Context

Can the call to `checkLength` skip the newline check? Where does
control go? Search the [validator](0049-typed-raise.md) and its calls.

```sh
rg -n 'checkLength|checkPattern|\?|Raise<|Catch<|attempt' docs/adr/00{49,50}-*.md
```

A search for `?` finds the forwarding call. To find the destination,
read the callee's return type and effects, then follow the enclosing
block or handler. Search for direct `Raise.raise` and `panic` calls too.

## Decision

Require `?` to mark a call that can pass a [typed raise](0049-typed-raise.md)
to its caller. The marker leaves the effect in the function signature.
A function that handles the call directly already names the catch.

```text
fn checkPattern(bytes: Bytes) -> Unit needs Raise<PatternError> {
    checkLength(bytes.len())?
    if matches(bytes, b"\n") {
        Raise.raise(PatternError.Newline)
    }
}
```

On empty input, `checkLength` raises `PatternError.Empty`. The
newline check never runs. The raise goes to the nearest matching
handler, even across an [`attempt`](0016-typed-blocks.md). The function
has no `Result` return type. The direct operation `Raise.raise` already
names the exit and returns `Never`.

| Expression | Success | Failure |
| --- | --- | --- |
| `read()?` on `Result<Bytes, ReadError>` | Yields bytes | Returns `Err` from the closest `attempt` or function |
| `check()?` on `Unit needs Raise<PatternError>` | Yields unit | Forwards the raise to a matching handler |
| `handle check() with Catch<PatternError>` | Produces `Ok(())` | Produces `Err(error)` here |

A bare `read()` can still bind the entire result. Reject a bare
`check()` even when its caller declares the effect. Apply the same
marker to calls forwarding [`Panic`](0048-panic-recovery.md). The
direct `panic(move info)` operation already names the exit. Neither `?`
nor a catch changes [`Abort`](0047-abort.md).

## When a call can fail both ways

```text
fn mixed() -> Result<Bytes, ReadError> needs Raise<PatternError>
```

Require an explicit catch when a call can both return a `Result`
and raise or panic. Reject `mixed()?` and `mixed()??`. Catch the
escaping effects first, then handle each result separately.

```text
let nested = handle mixed() with Catch<PatternError>
let readResult = nested?
let bytes = readResult?
```

| Binding | Type |
| --- | --- |
| `nested` | `Result<Result<Bytes, ReadError>, PatternError>` |
| `readResult` | `Result<Bytes, ReadError>` |
| `bytes` | `Bytes` |

The first `?` acts on the caught pattern error. The second acts on
the returned read error. The enclosing result must accept both, for
example through [an explicit union](0017-union-types.md). The caller
can match either value instead. If both failures carry the same type,
match before propagating to preserve which path failed.

This rule protects existing callers. If a library adds a raise to
`read()`, the old `read()?` requires a review. The cost is that
forwarding the raise unchanged through a mixed call now takes a catch
and an explicit re-raise.

### Rejected alternative

If `?` always forwarded raises first,
`let readResult = mixed()?` would forward `PatternError` and keep
`Result<Bytes, ReadError>`. A second `?` unwraps the result.
`mixed()??` can therefore exit to two different destinations.
Adding a raise to an existing call changes the meaning of its first
`?`. Suppose the caller already declares `Raise<PatternError>`.
Previously `discard read()?` forwarded a read error and discarded
only successful bytes. If `read` gains that raise, the same statement
would silently discard the entire returned result, including errors.

## What can a marker tell us about callbacks?

```text
fn visit<F>(bytes: Bytes, check: fn(Bytes) -> Unit needs F)
    -> Unit needs F {
    check(bytes)?
}
```

Check the callback against its declared possibilities. An open `F`
could include a raise, so keep the marker even when one caller passes
a pure check. That instance needs no runtime error branch.

For a callback returning a `Result`, require a pure callback or bound
its effect parameter with `NoRaise`.

```text
fn send<E: NoRaise>(line: Bytes, sink: fn(Bytes) -> Result<Unit, WriteError> needs E)
    -> Result<Unit, WriteError> needs E {
    sink(line)?
    sink(line)
}
```

The bound excludes `Panic` and every `Raise<T>` from `E`. Check the
declared effects even if the body never raises. The caller still
supplies ordinary permissions. An explicit `Abort` can still end the
process. A callback can catch its own raises before returning.

Apply the bound to every callback using that parameter, including a
callback returning `Unit`. A generic forwarder must prove the same
bound. A pure callback satisfies it. Search for `NoRaise` and `needs F`
in [the forwarder](../../tests/programs/callback-bound.alu). Follow
`write` to see why the caller needs `Stdout`. Changing the return type
of one callback preserves the bound on its sibling.

For `Unit needs Raise<PatternError>, Raise<ConfigError>`, a single
`?` marks both exits. Each error still goes to its own nearest matching
handler. A reader must follow both types. The marker alone finds the
call that can skip cleanup.

## Experiment

Run the [expression model](../research/complexity/propagation.py).

```sh
uv run --script docs/research/complexity/propagation.py
```

The parser gives `mixed()?` one syntax tree. The model applies both
policies to that tree. It checks 14 cases, including
a missing marker, a mismatched handler and equal error types. It uses
four fixed signatures with at most one raised type per call. It does
not implement generic callbacks or the [ownership checks for cleanup](0051-error-cleanup.md).

## Runnable callback example

Search the [three callback choices](../../tests/programs/callback-raise.alu)
for `check(n)?`, `visit(n, check)?` and `forward(`. Both helpers use a
marker because the caller chooses the effect set. Passing `accept` to
`forward` needs no catch. Passing `verify` requires `Catch<Issue>`.
Passing `validate` requires `CatchPanic`.

The [resolver](../../src/adr_0036_compiler_architecture/resolve/instances.rs)
shares a body between calls with the same callback control effects.
The checker verifies cleanup for [an unused generic helper](../../tests/programs/callback-skips-free.alu)
even before a caller supplies a raising function. The pure instance
has no runtime propagation branch. Each of the two raising instances
has one per helper. Run `cargo test --locked callback_exit`.

The [comparison](../research/callback-bounds.md) covers inferred
restrictions, fixed effect lists and `NoRaise`. Run
`cargo test --locked callback_bound` for the forwarding rules and
[an invalid writer](../../tests/programs/callback-bound-panic.alu).

The rule also covers an [open callback returning Unit](../../tests/programs/callback-result-open.alu)
passed through a helper that returns a Result. The helper can forward a
raise from `notify()?` or return an ordinary error. Neither `bridge(notify)`
nor `bridge(notify)?` accounts for both exits. In the [bounded forwarder](../../tests/programs/callback-result-forward.alu),
`E: NoRaise` ensures that control reaches `Buffer.free` after the call.
It still permits `Stdout`. Run `cargo test --locked callback_bound`.

## Method calls

Follow `candidate.validate()?` in [the pattern validator](../../tests/programs/method-exits.alu).
The method can raise `PatternError` or panic. Either exit skips the
read of `candidate.checked`. The two catches around `pattern.accepts()`
distinguish the causes. The method can mutate its local candidate.
A [catch around a write to the caller's record](../../tests/programs/method-catch-write.alu)
fails because recovery could expose a partial update.

Run `cargo test --locked method_exits` for the two exits, a missing
marker and a change to the receiver permission. Run
`cargo test --locked owned_results` for [a method borrowing a buffer](../../tests/programs/method-owned.alu).
The scheduled free runs on a caught error, failed output and success.
