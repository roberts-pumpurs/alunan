# Source files, functions, and expressions

```alu
fn main() -> Int {
    let n = 9 / 2 * 4;
    if n == 16 { 0 } else { 1 }
}
```

Save as `group.alu`. Run `alunan run group.alu`, then `echo $?`.
Expect 0. Change the expression to `9 / (2 * 4)`. Now `n` is 1
and the program exits with 1.

See the [language reference](README.md) and [grammar checks](../adr/1206-grammar-conformance.md).

## Source units

Run these checks from the repository root.

```sh
alunan check examples/line.alu
(cd examples/issue-auth/tests/caller && alunan check --locked)
```

Both checks pass. Passing [line.alu](../../examples/line.alu) by path
selects a standalone file. It can import libraries and declare modules,
but cannot use package dependencies from a nearby manifest.

Try `alunan check --json src/main.alu` inside the [caller](../../examples/issue-auth/tests/caller).
It exits 1 with `unresolved name issue_auth`. The package check resolves
that name through the [manifest](../../examples/issue-auth/tests/caller/alunan.toml).

The [module resolver](../../src/adr_0067_modules.rs#L363) processes
`mod`, `use`, visibility, and qualified paths. See [modules](modules.md)
for re-exports. The [flat parser](../../src/adr_0062_parser_architecture/mod.rs#L505)
reads one [`Declaration`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L8)
at a time. It accepts functions, records, enums, type aliases, traits,
implementations, effects, effect sets, handlers, and file imports.
Packages reject `import "file.alu";`. A bare statement cannot appear at
file scope. A standalone file with only comments lacks a declaration.

The [lexer](../../src/adr_0062_parser_architecture/lexer.rs#L83) skips
ASCII whitespace and `//` comments through the end of the line.
A newline cannot end a statement. Identifiers start with an ASCII letter
or underscore and can also contain decimal digits. The
[`Name` rule](../../src/adr_0062_parser_architecture/grammar.lalrpop#L245)
also admits `allocator`, `grant`, `as`, `only`, and `without`.
A [text literal](../../src/adr_0062_parser_architecture/lexer.rs#L315)
such as `"café"` must decode to UTF-8. In `b"abc"` and `b'a'`, use
`\xNN` for non-ASCII bytes. A single-quoted byte must decode to one byte.

## Function signatures

```alu
pub fn assemble<A>(part: Bytes, pending: &mut Buffer<A>, alloc: &mut Allocator<A>)
    -> Result<Line, OutOfMemory> from { part, pending } needs Alloc<A>, Free<A>
```

This [header](../../examples/search/src/scanner.alu#L143) says the returned
line can borrow from `part` or `pending`. Growing the buffer can allocate
and free storage. The [caller](../../examples/search/src/scanner.alu#L103)
writes `assemble(part, &mut pending, alloc)?` to propagate failure.

A [`Function`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L66)
has a header and a block. A module function can start with `pub`.
A trait method declaration or effect operation ends its header with
`;`. Compare `Output.line` with its implementation in
[`Terminal`](../../examples/line.alu#L4).

Read the [header](../../src/adr_0062_parser_architecture/grammar.lalrpop#L85) in order.

| Part | Example | Rule |
| --- | --- | --- |
| Name and [generics](../../src/adr_0062_parser_architecture/grammar.lalrpop#L74) | `fn assemble<A>` | Generic parameters can name lifetimes or types with optional bounds. |
| [Parameters](../../src/adr_0062_parser_architecture/grammar.lalrpop#L138) | `pending: &mut Buffer<A>` | Keep `()` even without arguments. `mut pending` allows reassignment. `&mut` makes the borrow mutable. |
| [Result](../../src/adr_0062_parser_architecture/grammar.lalrpop#L91) | `-> Result<Line, OutOfMemory>` | Always give a return type, even `-> Unit`. |
| Borrow sources | `from { part, pending }` | Name a parameter, a field or several sources in braces. A single type argument can carry [its own source](../../tests/programs/mixed-fields.alu#L10). |
| [Services](../../src/adr_0062_parser_architecture/grammar.lalrpop#L79) | `needs Alloc<A>, Free<A>` | List [effects](effects.md) without a trailing comma. |
| [Restrictions](../../src/adr_0062_parser_architecture/lexer.rs#L277) | `forbids Suspend` | Put restrictions last. |

Methods can take `self`, `&self`, `&mut self` or
[`self only { &count }`](../../tests/programs/mixed-fields.alu).
A callback names a function type, with optional lifetimes, result,
effects and restrictions. Compare the two contracts in the
[checksum visitor](../../examples/rust-checksum/src/bin/visitor.alu#L33).

```alu
fn accumulate<E: NoRaise>(input: Bytes, emit: fn(u32) -> Bool needs E forbids Suspend)
    -> u32 needs E forbids Suspend {
    visit(input, emit)
}
```

The first `forbids Suspend` applies to `emit`. The second applies to `accumulate`.

## Blocks and expression boundaries

```alu
fn advance(data: Bytes, end: usize) -> usize {
    let next = if end < data.len() { end + 1 } else { end };
    next
}
```

The semicolon ends the binding. The last expression supplies the
[block](../../src/adr_0062_parser_architecture/grammar.lalrpop#L265) value.
A block can contain zero or more statements and an optional final expression.
Use `?` to propagate a [recoverable error](errors.md).

* [Simple statements](../../src/adr_0062_parser_architecture/grammar.lalrpop#L332)
  end in `;`. These include bindings, assignments, `break`, `return` with
  a value, `defer`, `errdefer`, and expression statements. A semicolon
  alone does not [discard a result](../adr/0010-discard.md).
  The assignment operators `=`, `+=`, and `-=` cannot appear inside an
  argument.
* [Control statements](../../src/adr_0062_parser_architecture/grammar.lalrpop#L366)
  end at the closing brace. They include `if`, `while`, `loop`, and
  [`for item from step`](../adr/0224-iterators.md). A final
  [`if` with an `else`](../../tests/programs/else-if.alu) can supply a
  block's value. A statement that needs no value can omit the `else`.
* A [binding](../../src/adr_0062_parser_architecture/grammar.lalrpop#L308)
  accepts an `if` chain. An `if` falls outside
  [`Expr`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L376),
  so a call cannot take that conditional directly. Bind the value first.
  A repeated byte array such as `[0u8; 32]` requires an unannotated
  initializer. A plain braced block is also outside `Expr`.
  [Typed blocks](../../src/adr_0062_parser_architecture/grammar.lalrpop#L486)
  start with `-> Type` or `attempt -> Type`.

## Patterns

```alu
match visitLines(alloc, bind(visit, pattern)) {
    Ok(true) => 0,
    Ok(false) => 1,
    Err(_: ReadError) => fail(b"read failed"),
    Err(_: WriteError) => fail(b"write failed"),
    Err(_: OutOfMemory) => fail(b"out of memory"),
}
```

The [line search](../../examples/line.alu#L59) returns 0 for a match,
1 for no match and 2 for a failure. A [`match`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L488)
is an expression. Each [arm](../../src/adr_0062_parser_architecture/grammar.lalrpop#L425)
accepts an expression or a block after `=>`. In a binding, put the semicolon after the closing brace.

* `Ok(true)` tests the result and its Boolean payload.
  `Err(_: ReadError)` selects a member of the error union and leaves
  the cause unnamed. A [payload pattern](../../src/adr_0062_parser_architecture/grammar.lalrpop#L445)
  accepts a binding with an optional type name, a pair of names, a
  Boolean, or a qualified variant with optional payload names.
  It cannot contain an arbitrary expression or another `Ok(...)`.
* A [qualified variant](../../examples/websocket/src/frames.alu#L412)
  such as `ReceiveFailure.Read(count, cause)` binds its fields in order.
  A bare variant such as `None` has no payload. The checker verifies
  [coverage](../adr/0020-pattern-matching.md) against the input type.
* [Integer arms](../../tests/integer_match.rs#L28) take a literal or
  two literal endpoints. `1..4` excludes 4 and `1..=4` includes it.
  A name or arithmetic expression cannot supply an endpoint.
  `_` covers the remaining values.
* [`if let`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L279)
  tests a shared name. In [`if let Ok(i) = &index && i < data.len()`](../../tests/programs/if-let.alu#L4),
  the guard and success block can use `i`. A top-level `||` could bypass
  the binding and is rejected. Put a disjunction inside `&& (a || b)`.
* [`let else`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L337)
  requires `Ok(name)` or `Some(name)` with one immutable binding.
  In [`issue`](../../examples/issue-auth/src/lib.alu#L29),
  `let Ok(start) = MonoNow.now() else { return Err(IssueError.Clock); };`
  exits on failure. Only success reaches the use of `start`.

## Commas

```alu
fn identity(n: Int,) -> Int { n }
fn main() -> Int { identity(0,) }
```

Both trailing commas are optional. A leading or doubled comma fails parsing.
The [list rules](../../src/adr_0062_parser_architecture/grammar.lalrpop#L257)
differ on empty lists and the final comma.

| Rule | Uses | Empty | Final comma |
| --- | --- | --- | --- |
| `ParenList` | Function parameters, callback parameter types, call arguments | Yes | Optional |
| `BracedList` | Enum variants, match arms, owned field sets and complete record splits | Parses, subject to checking | Optional |
| `TrailingList` | Record fields in declarations and constructors | No | Optional |
| `List` | Generic parameters, type arguments, `needs`, braced `from` sources, enum payload types and variant bindings | No | No |

A [slice literal](../../src/adr_0062_parser_architecture/grammar.lalrpop#L471)
can omit the whole list in `&[]`. A nonempty one uses `List`.
A pair has exactly two entries and one comma. `(x)` groups an expression,
`()` is the unit value, and `(x,)` is invalid.

In the [header writer](../../examples/issue-http/src/header.alu),
`Status.Bad` ends the enum without a comma and its match arm ends with
one. Both lists follow [the same rule](../adr/1001-language-audit.md).
In a [single-field constructor](../../src/adr_0062_parser_architecture/field_tests.rs#L68),
write `Label { text, }` or `Label { text: text }`. The
[lexer](../../src/adr_0062_parser_architecture/lexer.rs#L203) leaves
`{ text }` available as a block after a name. A call such as
`report(line, pattern,)` accepts a final comma. The pattern `Ok(true,)`
does not.

## Operator precedence

```alu
fn expired(now: u64, start: u64) -> Bool {
    now < start || now - start >= 300000000000u64
}
```

If the clock goes backward, `||` skips the subtraction. Otherwise the
difference fits. See [`authorize`](../../examples/issue-auth/src/lib.alu#L42)
and [evaluation order](README.md#evaluation-order).

The tightest operator comes first. Parentheses override grouping.

| Rule | Forms | Grouping |
| --- | --- | --- |
| [`PostfixKind`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L497) | Named calls, `.field`, `.method(...)`, `.*`, `[i]`, `[a..b]`, `?` | Apply each suffix to the preceding result |
| [`Unary`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L407) | `!` | Right to left |
| [`Product`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L401) | `*`, `/`, `%` | Left to right |
| [`Sum`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L396) | `+`, `-` | Left to right |
| [`Compare`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L388) | `==`, `!=`, `<`, `<=`, `>`, `>=` | Left to right |
| [`Conjunction`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L382) | `&&` | Left to right |
| [`Expr`](../../src/adr_0062_parser_architecture/grammar.lalrpop#L376) | `\|\|` | Left to right |

A named call takes arguments directly after its name. An arbitrary
expression cannot take a call suffix. The [ownership forms](../../src/adr_0062_parser_architecture/grammar.lalrpop#L489)
`move`, `copy`, `&`, and `&mut` take a name before any suffix.
A minus sign can start a [negative literal](../../src/adr_0062_parser_architecture/grammar.lalrpop#L516).
General unary negation such as `-x` is unsupported.
`1 < 2 < 3` groups as `(1 < 2) < 3`. The second comparison fails because
the first returns `Bool`.

## Conformance and limits

Run the [grammar cases](../../tests/conformance/grammar/run.py) with
the [native build tools](../../tests/conformance/README.md) and an
absolute compiler path.

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/grammar/run.py
```

The [source edits](../../tests/conformance/grammar/acceptance.py) check
the line search and malformed variants with `check --json` and `fmt`.
The [execution cases](../../tests/conformance/grammar/precedence.py)
compare output from both engines with fixed expectations. In
[`precedence.alu`](../../tests/conformance/grammar/precedence.alu),
`9 / 2 * 4 % 7` gives 2. Grouping the divisor as `(2 * 4)` gives 1.
The first program prints `selected`. The second prints 10 and 12 instead.

Ordinary operand and argument order remains provisional. The
[syntax proposals](../roadmap.md#language-and-tooling-proposals) include
field shorthand, final commas in signatures and calls, integer matches,
conditional bindings, and cursor loops. These rules describe current
compiler behavior. The cases cover selected source forms and host
execution. They do not establish compatibility across releases.
