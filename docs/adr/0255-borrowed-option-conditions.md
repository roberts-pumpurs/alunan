# 0255. Inspect a named Option with if let

Status: Proposed

Primary scope: [Language guarantees](README.md#language-guarantees).

## Question

When the first guard rejects byte 255, does the second branch read the
next byte? Can `classify` still take the byte after the branches join?

```sh
rg -n 'fn next|cur\.next|&saved|move saved|classify' tests/programs/if-let-option.alu
```

In [`classify`](../../tests/programs/if-let-option.alu), only `cur.next()`
advances the cursor. Both tests read `&saved`. The first guard records
that it ran and tests for zero. The second branch recognizes 255 in the
same option. At the end of the input, neither guard runs. Follow
`move saved` to see where the function consumes the option on both paths.

## Decision

Allow `if let Some(x) = &opt` and `else if let Some(x) = &opt` under the
[borrowed condition rules](0226-conditionals.md). Require a shared
borrow of a named option. Bind a call result before inspecting it.
A bare name would hide whether the test consumes the option.

Test for `Some` before reading the payload. Only the remaining `&&`
tests and the selected body can use `x`. A false guard and `None` both
reach the next branch. A search for `None` misses this path. Read each
guard to see which present values also reach the fallback. Use
[`match`](0020-pattern-matching.md) when absence needs its own arm.

A [cursor byte](0224-iterators.md) is a value. A `Bytes` or `&str`
payload still borrows its [source](0025-bytes-and-text.md). A write
may follow the last read in the body or run on the fallback path.
If a view leaves the branch, its last use still limits writes to the
source.

To keep the payload after the declaration, use
[`let ... else`](0227-let-else.md). A call can supply a fresh option.
An existing option requires an explicit move. In either case the
failure block must leave the current path.

```alunan
let saved = cur.next();
if let Some(byte) = &saved && byte == 0u8 { return 1; }
let Some(value) = move saved else { return 2; };
```

## Prototype

[`if_pattern`](../../src/adr_0020_pattern_matching.rs) checks the same
`Some` binding as a match arm. [`then_branch`](../../src/adr_0036_compiler_architecture/lower/matching.rs)
emits `IsSome` and binds the payload on success. A failed guard uses
the same branch as a failed tag test.

```sh
cargo test --locked if_let
cargo test --locked let_else
cargo run --locked -- dump-ir tests/programs/if-let-option.alu
```

In `classify`, look for one call to `Cursor.next` and one move of its
saved result. The [engine test](../../tests/native_grep.rs) checks zero,
255 and exhaustion. It also reads the first byte of `é` through a text
view and a byte view. The [incremental test](../../tests/incremental.rs)
compares diagnostics after edits that remove a borrow, move or bound,
or reuse the option after the move.
