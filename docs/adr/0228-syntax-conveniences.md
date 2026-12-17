# 0228. Shorten same-name fields and allow trailing commas in signatures and calls

Status: Proposed

Primary scope: [Language guarantees](README.md#language-guarantees).

## Question

Who owns the two buffers after `withBorrow` calls `work`? Which field can
we shorten without hiding a transfer?

```sh
rg -n 'withBorrow|Pending |move pending|close\(move' tests/programs/chained-cleanup.alu
rg -n 'data: data|host: host|path: path' examples/websocket/src
rg -n 'fn (visitLines|runClient)|needs E$' src/library/visitLines.alu examples/websocket/src/bin/command/mod.alu
```

In [chained cleanup](../../tests/programs/chained-cleanup.alu), `work`
borrows both buffers. `withBorrow` still owns them when `work` returns.
The constructor then moves both into `Pending`. Follow `finishPair` to
the split and the calls that close the right buffer before the left.
Only `ok: ok` repeats a name without an ownership operation.

The same repetition occurs in [frame constructors](../../examples/websocket/src/frames.alu)
and [request validation](../../examples/websocket/src/handshake.alu).
The signatures of `withBorrow`, `visitLines` and `runClient` also end in
a callback. Appending a parameter today changes the callback line too.

## Decision

Allow a local name as a field initializer. Allow a final comma in
function parameters, callback parameter types and call arguments.
Here is the proposed spelling in the cleanup example.

```alunan
fn withBorrow<A, E: NoRaise>(
    mut left: Buffer<A>, mut right: Buffer<A>,
    work: fn(&mut Buffer<A>, &mut Buffer<A>,) -> Result<Unit, WriteError> needs E,
) -> Pending<A> needs E {
    let ok = match work(&mut left, &mut right,) {
        Ok(_) => true,
        Err(_) => false,
    };
    Pending { left: move left, right: move right, ok }
}
```

### Field initializers

```text
Constructor  = constructor "{" Initializers "}"
Initializers = Explicit ("," Field)* ","?
             | Name "," (Field ("," Field)* ","?)?
Field        = Explicit | Name
Explicit     = Name ":" Expr
```

`Message { opcode: Opcode.Binary, data }` reads the parameter `data`.
`UpgradeRequest { host, path }` reads both parameters. Each bare field
requires a local binding of that name in scope. Check `data` as if the
author had written `data: data`. A path, member, call, `move`, `copy` or
borrow still needs the colon and expression.
Keep special values such as `None` explicit.

The [lexer](../../src/adr_0062_parser_architecture/lexer.rs) recognizes
`Name { Name :` and `Name { Name ,` in expression position. It excludes
declarations, typed match arms, splits and `from { host, path }`.
For `only { x, y }` and `without { x, y }`, follow `FieldSelector` into
`FieldSet` and `ConstructorName` in the grammar. In a type, `Row only { x, y }`
selects fields. In an expression, `only { x, y }` constructs a record
named `only`. The parser needs neither capitalization nor the type table.

A single bare field needs the comma in `Label { text, }`. Without it,
the token pattern `Name { Name }` also matches the result type and body
in `fn identity(x: Bool) -> Bool { x }`. Keep that function valid.
Where an expression ends before an unexpected `{ text }`, suggest
`{ text, }` or `{ text: text }`. The comma remains optional after
an explicit initializer.

Keep the field name literal during [module resolution](../../src/adr_0067_modules.rs).
An import alone cannot supply the local. Record both roles of the token
at its original byte range. After local lookup, reuse the existing
[constructor checks](../../src/adr_0036_compiler_architecture/lower/records.rs).
Evaluate in source order, store in declaration order and keep the same
field requirements, loans and [copy rules](0013-moves-and-copies.md).
A bare `left` cannot transfer a buffer. Show `left: move left` in the
diagnostic when a transfer is required.

Searching for `data:` now misses some initializers. Run
`rg -n 'Message \{|Frame \{|\bdata\b' examples/websocket/src/frames.alu`
and follow the binding in the enclosing function. This also finds
unrelated reads. Searches for `move left` and `copy header` still work.

### Trailing commas

```text
ParenList<T> = "(" (T ("," T)* ","?)? ")"
```

In the [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop),
use `ParenList<Param>` in `Header`, `ParenList<ParameterType>` in callback
types and `ParenList<Expr>` in `Arguments`. This covers methods, policy
calls and `comptime` calls too. Use `TrailingList<T>?` inside the
parentheses. Struct declarations and constructors already use
`TrailingList`. Enum variants and match arms already allow a final comma.

A comma before `)` adds no argument. Line breaks and comments have no
effect. Keep `List` unchanged elsewhere, including type arguments and
`needs`. Keep grouping, pairs, patterns and handler captures unchanged.
The cost is that visually similar lists still differ. In particular,
`f(x,)` calls `f` with one argument and `(x,)` remains invalid.

## Precedent and feedback

[Rust's struct rules](https://doc.rust-lang.org/reference/expressions/struct-expr.html)
define `x` as `x: x`. In a [rust-analyzer report](https://github.com/rust-lang/rust-analyzer/issues/17117),
andrewbaxter wanted to keep longhand when a rename made the names
match. Keep both spellings. Formatting and renaming must preserve an
explicit initializer. A rename of just the parameter in `{ host, path }`
must expand the first field to `host: server`. Renaming just the field
produces `server: host`. Plain text replacement changes both roles.

Rust permits trailing commas in [parameters](https://doc.rust-lang.org/reference/items/functions.html)
and [calls](https://doc.rust-lang.org/reference/expressions/call-expr.html).
In [Kotlin's discussion](https://discuss.kotlinlang.org/t/language-feature-request-trailing-commas/2511),
chuck wanted to reorder parameters without touching the old last line.
The thread also raised the risk of overlooking an omitted argument.
Allow the comma on either side of a call boundary, but keep the arity
check. If `f` takes two arguments, `f(x,)` must still fail.

## Alternatives left out

* **Struct update.** Rust's [update syntax](https://doc.rust-lang.org/reference/expressions/struct-expr.html#functional-update-syntax)
  moves or copies the remaining fields. A [reader expected the base first](https://users.rust-lang.org/t/why-the-struct-update-syntax-is-confusing/105305)
  as in a JavaScript spread with overrides.
  Reject `Pending { ok, ..old }`. The reader would have to find the
  declaration to identify both transfers. Also reject bare `..`.
  [steffahn pointed out](https://internals.rust-lang.org/t/extend-field-init-shorthand/19624/3)
  that a newly added field could silently capture an unrelated local.
  Keep the missing-field error.
* **Digit separators.** Both WebSocket buffers are easy to find with
  `rg -n 1048576 examples/websocket`. That search misses `1_048_576`.
  [Rust permits underscores](https://doc.rust-lang.org/reference/tokens.html#integer-literals)
  where [scottmcm typed `1_32` for `1_i32`](https://github.com/rust-lang/rust-clippy/issues/3091).
  The typo compiled. Keep Alunan's current digit and suffix rules.
  The lexer reads decimal and hexadecimal integers, but rejects
  underscores in the digits.
* **Raw strings.** [The JSON example](../../examples/rust-json/src/main.alu)
  needs both real newlines and a literal JSON escape. [Rust raw byte strings](https://doc.rust-lang.org/reference/tokens.html#raw-byte-string-literals)
  preserve every backslash. [A regex author tried to escape a quote](https://users.rust-lang.org/t/escape-speech-marks-in-regex/4266)
  and got a token error. Keep ordinary escapes until the examples
  justify a second delimiter and its diagnostics.
* **Named exits.** [Rust labels](https://doc.rust-lang.org/reference/expressions/loop-expr.html#loop-labels)
  select an enclosing loop. [A user tried `break outer`](https://users.rust-lang.org/t/break-with-label/19245)
  without the lifetime-style quote. [Grep](../../examples/grep.alu)
  breaks before entering the inner loop. Keep plain `break`. An outer
  exit would also need rules for cleanup across intervening scopes.

## Prototype

Search for `FieldInit` and `ParenList` in the
[grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop).
For a bare field, the parser gives the field name and the local read
the same byte range. The module resolver leaves both alone. Follow
`FieldLocal` in [lowering](../../src/adr_0036_compiler_architecture/lower.rs)
to the local lookup and copy check. An explicit initializer keeps a
separate range for its expression.

Run `cargo test --bin alunan field_tests` for the
[diagnostics](../../src/adr_0062_parser_architecture/field_tests.rs).
Run `cargo test --test field_initializers` on macOS with Apple silicon
to compare interpreter output, native output and generated C for
[temporary variants](../../tests/field_initializers.rs) of the label
and WebSocket constructors. The request test checks the request line
and Host header without opening a connection. Run `cargo test chained_cleanup`
to compare release order for both spellings of `withBorrow`.

## Acceptance tests

Run the same cases through `alunan check`, `build` and `run` with the
[default checks](0058-tooling-defaults.md).

1. Compare both spellings of `withBorrow` in the
   [native cleanup test](../../tests/native_grep.rs). On success require
   `left\nright\n` and release order `21`. On a failed first write
   require no output and the same release order. Reject bare `left`
   at its name and reject reuse after `left: move left`.
2. Build the WebSocket request with both fields short. Rename only
   `host` in each role and check the same request bytes. Remove the
   local in a minimal constructor and import a namesake. Report the
   missing local at `host`. Reject `{ host: host, host }` at the second
   initializer, an unknown field at its name and a missing `path` at
   the constructor.
3. In [struct-view](../../tests/programs/struct-view.alu), accept
   `Label { text, }` and require `aa\naa\n`. Reject `Label { text }`
   in its place. Accept the identity function above, a typed match arm,
   an enum declaration and a field selection as before.
4. Accept empty calls and a final comma after a method argument or a
   callback ending in `forbids Suspend`. Reject a suspending callback.
   For a two-argument function, report the arity error in `f(x,)`.
   Reject `f(,)`, `f(x,,)` and `fn f(x: Bool,,) -> Bool { x }` at the
   stray comma. Recover at the next statement or declaration and
   report an independent error there.
