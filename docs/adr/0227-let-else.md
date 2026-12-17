# 0227. Bind a payload with let-else when failure leaves the block

Status: Proposed

Primary scope: [Language guarantees](README.md#language-guarantees).

## Question

Can a bad text fragment advance `self.validated`? What happens if the
fragment ends halfway through a valid character?

```sh
rg -n 'fn append|utf8Prefix|InvalidText|self\.validated' examples/websocket/src/frames.alu
rg -n 'fn utf8Prefix|incomplete|offset\(' src/library/bytes.alu
```

[MessageState.append](../../examples/websocket/src/frames.alu) currently
extracts a count with a [match](0020-pattern-matching.md).

```alunan
let count = match utf8Prefix(&message[offset..end]) {
    Ok(n) => n,
    Err(_) => { return Err(SessionError.InvalidText); },
};
self.validated = offset + count;
```

Follow [utf8Prefix](../../src/library/bytes.alu) to distinguish the two
cases. An invalid sequence returns an error and skips the assignment.
An incomplete suffix counts as success. The count stops at the start of
that suffix. The caller needs the [bound on the count](0161-utf8-prefix.md)
to prove that the addition fits.

## Decision

Use [`if let`](0226-conditionals.md) to inspect a borrowed result
or [option](0255-borrowed-option-conditions.md) inside a branch.
Use this declaration when the successful binding must stay in scope
after the failure block.

Allow a local declaration to bind one payload when the other case
cannot reach the next statement. In the frame reader, bind `count`
directly in the success pattern.

```alunan
let Ok(count) = utf8Prefix(&message[offset..end]) else {
    return Err(SessionError.InvalidText);
};
self.validated = offset + count;
```

With this spelling, `rg -n '^\s*let\s+(Ok|Some)\(' -g '*.alu'` finds
declarations at the start of a line. Follow `count` directly to the
assignment. A search for `Err(_)` will miss the discarded error.
Read the initializer's return
type to see which failures share the exit. Adding a non-owning error to
that type gives it the same treatment. Keep an exhaustive `match` when
a new case should force review.

### What the declaration accepts

[`PlainLet`](../../src/adr_0062_parser_architecture/grammar.lalrpop)
covers typed names, inferred names, pairs and records. Only the new
statement form accepts a constructor.

```text
LetElse = "let" Constructor "(" Name ")" [ ":" Type ] "=" Input "else" Block ";"
Constructor = "Ok" | "Some"
Input = call | method call | "move" Name
```

Require a fresh, immutable name. Reject `_`, `mut`, and shadowing.
`Ok(x)` selects every success of a [Result](0009-recoverable-errors.md).
`Some(x)` selects a present [byte](0224-iterators.md) or
[view](0025-bytes-and-text.md).
Both patterns can fail by type. Plain name, pair and record declarations
still have to match every input. An irrefutable `let x = f() else { ... };`
gets a diagnostic at `else` suggesting plain `let`.

As with a [typed let](../../src/adr_0036_compiler_architecture/lower.rs),
the annotation supplies the expected type of the whole initializer.
Infer it when omitted. In `readLength`, this declaration binds `count`
as `usize`.

```alunan
let Ok(count): Result<usize, Overflow> = readBig(&ext[0..8]) else {
    return Err(SessionError.Protocol);
};
```

Reject `Ok(count): usize` at the annotation. In a match, `Ok(n: T)`
can select a union member. Reject that narrower pattern here and point
to `match`. Do the same for `Err(e)`, nested patterns and alternatives.
This keeps the omitted case exactly `Err(_)` or `None`.

Use existing name tokens for the constructors. Recognize the opening
parenthesis after the name before parsing a typed or untyped plain
binding. Keep the final semicolon required by `Item`. A missing `else`
after a refutable pattern should point to the end of the initializer.

Check the outer expression form after grouping. Arguments keep their
ordinary syntax. An outer `if`, `match`, block, `attempt`, `&&`, `||` or
`?` requires a separate binding. At `let Ok(n) = readBig(data)? else`,
point to `?`. It would forward the error before the pattern sees it.
Parentheses do not change that rule. A separate local makes it clear
which `else` chooses the input and which handles failure.

```alunan
let result: Result<usize, Overflow> = if wide { readBig(data) } else { Ok(0) };
let Ok(n) = move result else { return 1; };
```

### Scope and control flow

Evaluate the input once. Reuse [pattern coverage](../../src/adr_0020_pattern_matching.rs)
for the selected case and its complement. Use the same tag test, payload
projection and success facts as the corresponding [match arms](../../src/adr_0036_compiler_architecture/lower/matching.rs).
Only the matching path continues. Preserve the count bound above without
a second check, a new runtime flag or a slot for a fallback value.

Give the name the [scope of a local](../../src/adr_0062_parser_architecture/names.rs)
after the declaration through the end of the enclosing block. It is
absent from the initializer and the `else` block. Locals in `else` end
there. In a loop each iteration gets a fresh binding.

Check the failure block for a reachable path to the next statement,
even if that statement never reads the name. Accept an explicit
function return, a `break` targeting a loop around the declaration,
or a [Never](0046-never.md) call. Both arms of an `if` can leave by
different routes. Keep the usual loop progress, effect and permanent
handoff checks. A failed termination proof cannot establish divergence.
Alunan has no `continue` statement. This proposal adds none.

```alunan
fn nonemptyHit(text: &str, needle: &str) -> Bool {
    let Some(hit) = findText(text, needle) else { return false; };
    bytes(hit).len() > 0
}
```

Reject these failure blocks. Point to the path that can reach the
closing brace and mark the binding that would be missing. Assume
`strict` is a Boolean parameter. Test `report()?` in a function that
can forward its error.

| Replacement | Why it fails |
| --- | --- |
| `else { false };` | A value does not return from the function. Use a value-producing match. |
| `else { if strict { return false; } };` | The other path falls through. |
| `else { loop { break; } };` | The break leaves only the inner loop. |
| `else { report()?; };` | A successful report falls through. |

### Ownership and cleanup

A call supplies a fresh value. Require [explicit transfer](0013-moves-and-copies.md)
for an existing one. In `let Some(text) = move hit else { return (); };`,
`hit` is gone on both paths. Moving the option preserves the loan on
the [source bytes](../../tests/programs/text-search-refill.alu) through
the last use of `text`. Reject a conflicting refill at the write.
Point a second use of `hit`, even inside `else`, back to `move hit`.

For an owning success, transfer the obligation to the new local.
In a function returning an integer status, schedule cleanup after
[prepare](../../tests/programs/match-block.alu) succeeds.

```alunan
let Ok(data) = prepare(alloc) else { return 2; };
defer Buffer.free(move data, alloc);
```

Only success schedules this release. Deleting it without another release
or transfer must fail. On failure check the omitted case exactly as a
consuming match would. Reject this declaration at `Ok(done)`.

```alunan
let Ok(done) = Database.close(move db) else { return 1; };
```

The [close error](../../tests/programs/pending-close.alu)
owns a `PendingClose`. Name that owner in the diagnostic and suggest
`match` with `Err((pending, reason))`. The exit cannot abandon it.

The declaration creates no [attempt](0016-typed-blocks.md) or handler.
An explicit `return` inside an attempt still exits the function. A
`?` in an argument or in `else` keeps its [ordinary destination](0050-explicit-propagation.md).
If an argument propagates, neither pattern nor failure block runs.
Keep required markers and catches for raises, panics and mixed calls.

For each scope the exit leaves, including the failure block itself,
run scheduled [defer](0052-defer.md) releases in reverse order.
Run [errdefer](0051-error-cleanup.md)
according to how its function or attempt exits. Matching an `Err` then
returning `Ok(false)` is a successful return. A break alone triggers
no error cleanup. An abort runs neither release. A scheduled release
cannot justify stranding an owner at a permanent handoff.

## Alternatives and experience

[Rust RFC 3137](https://rust-lang.github.io/rfcs/3137-let-else.html)
puts the exit beside the binding. The [Rust Reference](https://doc.rust-lang.org/reference/statements.html#let-statements)
requires divergence and restricts trailing braces and lazy Boolean
expressions. [dhm's double-else example](https://internals.rust-lang.org/t/rfc-idea-let-else-easy-early-returns-when-pattern-matching/10988/7)
shows why even a parseable initializer can be hard to read. Restricting
the outer form costs an extra local for complex inputs. It also keeps
Alunan's existing `let x = if ... else ...;` unambiguous.

In Rust, [hystericfleece wanted to log and forward the original error](https://users.rust-lang.org/t/let-else-syntax-feels-underwhelming/129240/5).
[BurntSushi defended the form for exits independent of the value](https://users.rust-lang.org/t/let-else-syntax-feels-underwhelming/129240/12).
Use that distinction here. Keep `match` inside `utf8Prefix`, where
`e.incomplete()` changes the answer. Give `else` no implicit error name
or second pattern. Use `let data = prepare(alloc)?;` to forward an
unchanged error. In the frame reader, `utf8Prefix(...)?` would try to
forward a `Utf8Error` outside the declared error union.

[Swift's guard statement](https://github.com/swiftlang/swift-book/blob/main/TSPL.docc/ReferenceManual/Statements.md#guard-statement)
also keeps bindings after a mandatory exit on failure. It accepts a
list of conditions. [Scott Matthewman explains why treating guard as an inverted if loses the scope distinction](https://forums.swift.org/t/rename-guard-to-unless/934/3).
[Erica Sadun objects to assignment syntax for case tests](https://forums.swift.org/t/pitch-replace-if-guard-case-with/4175).
Require the pattern before `=` to introduce a name. Leave Boolean
tests to `if`. ADR 0226 separately proposes `if let Ok(x) = &result`.
It borrows a named result. Only later tests and the matching branch see
`x`, and both paths can rejoin. Here `move result` consumes the result
and only the matching path continues. Neither proposal depends on the other.

## Prototype checks

Search for `LetPayload` in the [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
to find the two arms the parser builds. Follow `MatchUse::LetElse` in
[lowering](../../src/adr_0036_compiler_architecture/lower/matching.rs).
The compiler checks both arms with match coverage. The success block
projects the payload once and continues with that local. The failure
block must leave before the next statement can use the name.

Run `cargo test --locked let_else`. The [reader test](../../tests/incremental.rs)
compares temporary versions of [trait-count](../../tests/programs/trait-count.alu).
Both print `query` twice on success and once if the first read fails.
Both prove the two slice bounds. The [cleanup tests](../../tests/support/let_else.rs)
inject allocation and write failures in the [interpreter](../../src/adr_0004_allocation/tests.rs)
and [native code](../../tests/native_grep.rs) on Apple silicon.
They check one release per successful allocation and the order of
releases when an exit leaves an attempt.

In a temporary WebSocket package, both binaries passed `check` after
the rewrites in `readLength` and `MessageState.append`. A separate
program ran the prefix check with each spelling in both engines.
Starting at zero, `ED A0` returned `InvalidText` and `F0 9F` left
`validated` at zero. Appending `8C 8D` advanced it to four.

## Staged acceptance tests

1. Check parsing, types and scope with the frame examples and
   [optional text](../../tests/programs/text-search.alu). Reject a missing
   semicolon, a mismatched constructor, a bare owner and use of the name
   in either the initializer or failure block. Keep plain typed `if`
   initializers and existing pair and record splits unchanged.
2. Run the four fallthrough cases above and accept a surrounding loop
   break and a checked [event loop call](../../tests/programs/never.alu).
   In the frame reader, expect `InvalidText` for `ED A0` and no advance
   for `F0 9F` until `8C 8D` completes the character.
   Compare the two [reader calls](../../tests/programs/trait-count.alu)
   with their match versions. Count one call each on success and skip
   the second after a first failure. Prove the same slice bounds.
3. Inject allocation and write failures after adapting the buffer example.
   Expect one free per successful allocation and none for a failed one.
   Check release order on break and return. Inside an attempt, verify
   that a failed argument with `?` skips `else` and exits only the attempt.
   An explicit `return Err(...)` in `else` must exit both bodies and run
   both sets of scheduled error releases, innermost first.
   Reject the lost retry handle and a refill before the last view use.
   Move the refill after that use and accept it.

Require the same diagnostics in `alunan check`, `build` and `run`. Compare
clean and cached checks after changing a return to a value. Compare
outputs and release counts in the interpreter and native code.

Defer borrowed inputs (`&result`, `&mut result`), mutable bindings,
additional patterns and condition chains. Use [borrowed match](../../tests/programs/named-release.alu)
when a deferred release already reserves the input's final move.
