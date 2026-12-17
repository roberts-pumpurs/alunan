# 0226. Allow `else if` and inspect a borrowed Result or Option with `if let`

Status: Proposed

Primary scope: [Language guarantees](README.md#language-guarantees).

## Question

Does the I²C controller send a stop after it loses arbitration? Who owns
the transfer error at that point?

```sh
rg -n 'fn complete|ArbitrationLost|if lost|bus\.stop|move work' src/library/i2c.alu
rg -n 'Fault\.Lost|bus\.stops == 0' tests/library/i2c.alu
```

In [`complete`](../../src/library/i2c.alu), follow `ArbitrationLost` through
`let lost = match &work` to `if lost`. The match borrows `work`. The branch
retires the controller and moves the result into `mapErr` before the call
to `bus.stop()`. The [controller test](../../tests/library/i2c.alu) checks
that one command byte went out and no stop followed.

Put the pattern on the branch that skips the stop.

```alunan
if let Err(TransferError.ArbitrationLost(_, _)) = &work {
    bus.retire();
    return (move work).mapErr(BusError.Transfer);
}
```

A search for `ArbitrationLost` now finds the early return beside the
test. A search for `match &work` misses this inspection. Search for
`&work` and `move work` to trace ownership. Follow the definition of
`TransferError` to list the cases that still reach `bus.stop()`. A new
variant also takes that path. Keep an exhaustive [`match`](0020-pattern-matching.md)
when adding a case should force a review.

## Before the prototype

At `2af85bf`, the [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
accepts `if` in `Control` and `InitialValue`. Search for `Statement::If`,
`fn branch(` and `fn conditional(` in
[lowering](../../src/adr_0036_compiler_architecture/lower.rs). The enclosing
block determines whether a final control statement supplies a value.

To reproduce the probes, replace the body of `pick` with each row and
run `alunan check probe.alu`. For the argument probe, add
`fn id(i: Int) -> Int { i }`.

```alunan
fn pick(p: Bool) -> Int { if p { 1 } else { 2 } }
fn main(argv: &[Bytes]) -> Int { pick(argv.len() > 1) }
```

| Body of `pick` | Compiler result |
| --- | --- |
| `if p { return 1; } 2` | Accepts a statement without `else`. |
| `if p { 1 } else { 2 }` | Accepts a function tail. |
| `let x: Int = if p { 1 } else { if !p { 2 } else { 3 } }; x` | Accepts a nested initializer. |
| `let x = if p { 1 } else { 2 }; x` | Infers `usize` and rejects `x` at the `Int` return. |
| `return -> Int { if p { 1 } else { 2 } };` | Accepts a [typed block](0016-typed-blocks.md). |
| `if p { return 1; } else if !p { return 2; } 3` | Expects `{` at the second `if`. |
| `return if p { 1 } else { 2 };` | Expects an expression. |
| `id(if p { 1 } else { 2 })` | Expects `)` or `,` in the argument list. |
| `if let Ok(x) = getByte(b"a", 0) { return 1; } 2` | Expects an expression at `let`. |
| `if p && let Ok(x) = getByte(b"a", 0) { return 1; } 2` | Also rejects `let`. |

The tail and nested initializer both return exit status 2 with
`alunan run probe.alu` and 1 with `alunan run probe.alu -- a`.
Direct assignment of an `if`, parentheses around it and an unbraced
`match` arm starting with `if` also fail to parse. The compiler rejects
`if let Ok(x) = &r` even with a named result.

## Decision

### Allow another conditional after `else`

Read `else if q { a } else { b }` exactly as
`else { if q { a } else { b } }`. Apply this rule in every existing
conditional position. For example, search for `pending > 0` in the
[URI parser](../../src/library/uri.alu). A percent sign inside an escape
must pass the hex check. Only a percent sign outside an escape starts one.

```alunan
if pending > 0 {
    if !hex(c) { return false; }
    pending -= 1;
} else if c == b'%' {
    pending = 2;
} else if !self.accepts(c) {
    return false;
}
```

Keep braces around each body and the existing [semicolon rules](0062-parser-architecture.md).
A statement can fall through without a final `else`. It cannot silently
[discard](0010-discard.md) an arm's value. A conditional used for a value
requires a final `else`, even when the tests look exhaustive.

Keep the existing expression positions. Bind the result first or put
a typed block in the larger expression. For example,
`id(-> Int { if p { 1 } else { 2 } })` passes the probe. Allowing `if`
anywhere an expression fits would save the block annotation here, but
would also put whole branches inside argument lists and operators.
Leave direct `return if`, assignment, general operands and a ternary
operator out of this change.

### Allow one shared pattern per condition

Start an `if` or `else if` condition with `let Ok(pattern) = &name`
or `let Err(pattern) = &name` for a named `Result`. For a named
[`Option`](0255-borrowed-option-conditions.md), use `if let Some(x) = &opt`
or `else if let Some(x) = &opt`. Use the same payload patterns, types
and permissions as `match &name`. Allow ordinary
`Bool` tests after the pattern, each introduced by `&&`.

```alunan
fn byte(data: Bytes, index: Result<usize, Overflow>) -> u8 {
    if let Ok(i) = &index && i < data.len() {
        data[i]
    } else {
        0u8
    }
}
```

The equivalent nested match repeats the fallback in
`Ok(i) => { if i < data.len() { data[i] } else { 0u8 } }` and
`Err(_) => 0u8`. The new spelling shares the fallback. Use `match`
when the two failures need different answers.

The pattern must come first. In a condition with a binding, reject
top-level `||`. Write `&& (a || b)` for a Boolean alternative after
a successful match. Reject a second `let` and a pattern test under `!`.
A `let` clause cannot stand alone as a Boolean expression.
Plain Boolean conditions keep their
current precedence. Add no `while let` or match guards. [ADR 0227](0227-let-else.md) covers
the separate `let ... else` declaration.

### Check each path

1. Evaluate each reached test once, left to right. Short-circuit `&&`
   and `||`. A mismatch or false guard skips the remaining conjuncts
   and tries the next branch. The first successful branch skips all
   later tests. Check [effects](0007-explicit-effects.md) in every test
   and body, even when a test can skip them. A false guard preserves
   earlier writes. A failed `?` exits the nearest enclosing `attempt`
   or the function without trying `else`.
   Keep the usual cleanup on every exit.
2. Introduce pattern names after success, through the remaining tests
   and the selected body only. Reject shadowing. Each body has its own
   scope. A failed guard leaves no pattern binding or loan from that
   inspection in the next condition or `else`. On success, use normal
   last-use rules. In `complete`, no payload survives the test, so the branch
   can move `work`. A [view](0053-conditional-borrows.md) returned by a
   branch still borrows its source through the view's last use.
3. Reject bare owners, `move`, `&mut` and temporary inputs in a pattern
   condition. Name a call result before inspecting it. Use `match move`
   to account for every owned payload, including resources on failure.
   The pattern never frees an owner. Check ordinary moves in tests and
   bodies on every path. A later use requires an available owner on
   every path that reaches it.
4. Carry [refinements](0034-general-refinements.md) along the paths that
   prove them. In `byte`, check the success tag before reading `i` and
   use the bound for the index without a second check. The fallback
   proves neither `Err` nor an out-of-range index. Keep only facts
   common to incoming paths and invalidate facts after relevant writes.
   Generate no runtime flag to remember which test failed.
5. Pass the expected type to each value arm, including the last
   `else`. Without an expected type, require the same inferred type
   on every path that supplies a value. Infer no new union. In a
   conditional initializer a reachable block without a tail supplies
   `Unit`. A function must still return its declared type. A `return`,
   `break` or `Never` path supplies no value. If no path reaches the
   join, there is no value to bind.

## Why stop at one binding?

[Rust's original `if let` proposal](https://rust-lang.github.io/rfcs/0160-if-let.html)
removes an empty match arm. [Rust's let chains](https://rust-lang.github.io/rfcs/2497-if-let-chains.html)
also reduce nesting when one lookup depends on another. The
[Rust Reference](https://doc.rust-lang.org/reference/expressions/if-expr.html)
allows bindings between Boolean tests. In the
[Rust Internals discussion](https://internals.rust-lang.org/t/if-let-where/20423),
ISibboI found interleaved bindings harder to read. That objection matters
here because a search for `if let` would miss `if ready && let ...`.
Keep the first binding searchable. Accept the extra nesting in
[the two-result example](../../tests/programs/borrow-pair.alu), where
the second match also needs exclusive access.

[Rust 2024 shortened temporary lifetimes before `else`](https://doc.rust-lang.org/edition-guide/rust-2024/temporary-if-let-scope.html)
to avoid cases such as a read lock blocking a write. The successful
body poses a separate problem. [Yanni Wang's mutex example](https://stackoverflow.com/questions/79621758/why-is-the-lock-in-rust-held-throughout-the-if-let-block)
shows a second lock attempt inside the body. Wang expected the first
guard to expire after `take()`. Requiring `&name` keeps creation and
[release](0014-explicit-cleanup.md) of an Alunan owner outside the
pattern test. Naming an owner costs a line and makes the programmer
responsible for its lifetime on both paths.

[Rust 1.95 added bindings in match guards](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/).
In the [release discussion](https://www.reddit.com/r/programming/comments/1so54le/rust_1950/),
turunambartanen asked when `compute(x)` runs in the example, while
Karma_Policer found the alternatives harder to read. Those are reader
judgments. Keep the second operation inside the arm so that a reader
can see which pattern permits the call.

[Swift revised its condition grammar](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0099-conditionclauses.md)
to separate clauses with commas, repeat binding keywords and remove
`where` from conditions. In [the Swift review](https://forums.swift.org/t/review-se-0099-restructuring-condition-clauses/2808),
Brent Royal-Gordon read the proposed semicolon as a statement ending
and suggested `&&`. Alunan already ends statements with semicolons and
short-circuits `&&`. Reuse `&&` for the bound check in `byte` instead
of introducing another separator or a guard keyword.

## Stage one prototype

Stage one added `else if` in statements, initializers and function
tails. Search for `ElseBody` in the
[grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop).
After `else`, the parser puts the next `if` in a one-statement block.
Its span starts at that `if`. `RequiredElse` keeps an initializer from
ending without a fallback. For a function tail,
[lowering](../../src/adr_0036_compiler_architecture/lower.rs) checks
the final branch in `BlockKind::ReturnArm`.

Run `cargo test else_if` on macOS with Apple silicon to compare both
engines. In the [branch test](../../tests/programs/else-if.alu), each
predicate prints its label on a separate line. With one argument, both
engines print `A` and `B` once each and skip `C`. The
[cleanup test](../../tests/programs/else-if-attempt.alu) checks that a
failed `getByte` in the second condition skips the fallback and releases
the inner buffer before the outer one.

The [bounds test](../../src/adr_0062_parser_architecture/tests.rs)
reads `data[i]` in an `else if` after `i >= data.len()` failed.
Adding `&& skip` to the first test loses that proof. When `skip` is
false, an out-of-range index can reach the read.

## Stage two prototype

An `if` or `else if` can start with one `Ok` or `Err` pattern on a
shared, named `Result`. The pattern can have the same payload as in
`match &name`. Follow it with zero or more `&&` tests. Parenthesize
a Boolean alternative as in `&& (a || b)`. Bind a call result to a
name before testing it. Use `match` for ownership transfer, exclusive access
or an exhaustive check. [ADR 0255](0255-borrowed-option-conditions.md)
extends this prototype to `Some` with the same guard and fallback rules.
A second `let`, `while let` and guards on match arms remain out of scope.

Search for `IfBranch` in the [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
and `then_branch` in [lowering](../../src/adr_0036_compiler_architecture/lower/matching.rs).
The tag test precedes the payload read. A mismatch and a false guard
jump to the same fallback. The [loan checker](../../src/adr_0060_loan_analysis.rs)
keeps a shared buffer binding live through its last read, even when
the first call to `bytes()` comes after the guard. The fallback can
borrow the result exclusively. A view that leaves the selected body
still prevents a move until its last use.

Run these checks on macOS with Apple silicon.

```sh
cargo test if_let
cargo test else_if
cargo test let_else
cargo run -- dump-ir tests/programs/if-let.alu
cargo run -- dump-c tests/programs/if-let.alu
```

With `b"xy"`, [`byte`](../../tests/programs/if-let.alu) returned `b'y'` for
`Ok(1)` and zero for both `Ok(2)` and `Err(Overflow)` in both engines.
The generated C for `byte` and its [nested match](../../tests/incremental.rs)
each had one tag test, one payload read and one bounds test.
After the incremental test removed the bound, both warm and clean
checks rejected `data[i]`.
The [cleanup cases](../../tests/support/if_let.rs) compared both spellings
on success, mismatch, a false guard and a guard that exited through
`?`. Both engines released the inner buffer before the outer buffer,
once each. When allocation failed, they released only the buffers
they had acquired.

The library still uses `match &work`. To test the proposed replacement,
rebuild the compiler in a temporary copy because it embeds the library.

```sh
cargo test --test packages i2c_keeps
variant=$(mktemp -d)
git archive HEAD | tar -xf - -C "$variant"
(
    cd "$variant"
    sed -i '' '/let lost = match &work {/,/if lost {/c\
    if let Err(TransferError.ArbitrationLost(_, _)) = \&work {
' src/library/i2c.alu
    cargo test --test packages i2c_keeps
)
```

Both versions passed the [controller test](../../tests/library/i2c.alu)
in the interpreter and the native executable. Arbitration loss retired
the controller after one command byte and zero stops. Success, rejection,
a short reply, an unknown device, stop failure and a short reply followed
by stop failure kept their original outcomes.

## Staged acceptance

Apply the same checks in `alunan check`, `build` and `run`. Compare
interpreter and native results at each stage. Neither stage needs a flag.

1. **Accept `else if` independently.** Compare the URI rewrite with
   the nested original. [`validOriginForm`](../../tests/programs/http-uri.alu)
   must accept `/%41` and reject `/%%1` and `/%`. Exercise
   every arm of a typed and an inferred initializer. Count calls to
   effectful predicates and check that later tests never run after a
   success. Reject a non-`Bool` at the test, a missing final `else`
   at the end of a value chain and a wrong arm type at its tail.
   Show the expected type or point to the first conflicting tail.
2. **Accept borrowed patterns with Boolean guards.** Run the controller
   test before and after the rewrite. In `byte`, use `b"xy"` with
   `Ok(1)`, `Ok(2)` and `Err(Overflow)`. Expect `b'y'`, zero and zero.
   Check that the mismatch skips the guard and that a guard error
   propagated by `?` skips the fallback. Verify one release per owned
   buffer on success, mismatch, false guard and early exit. Reject a
   missing effect at the call, a missing bound at `data[i]`, a use of
   `i` in `else if`, `else` or after the join, and a move before a
   borrowed view's last use. Point to the conflicting use. Reject
   `if let Ok(i) = lookup()` at the call and suggest naming the result.
   For `move` or `&mut`, suggest the corresponding `match`. Flag a
   misplaced or second `let` at that token and suggest a nested test.
   Reject `if let Ok(i) = &index || ready` at `||` because `ready`
   could select the body without binding `i`.
