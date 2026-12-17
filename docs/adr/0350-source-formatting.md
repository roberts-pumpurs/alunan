# 0350. Format Alunan source without changing tokens

## Question

Does `classify` consume the saved byte when the first guard fails?
Can a reader still find the transfer after running `alunan fmt`?

```sh
rg -n 'fn classify|move saved|Some\(byte\) = &saved' tests/programs/if-let-option.alu
```

In [the cursor example](../../tests/programs/if-let-option.alu), both
guards borrow `&saved`. Follow the [let-else](0227-let-else.md) after
the second guard. Only that statement moves `saved`. Keep both the
borrow and the move explicit. A formatter that prints a lowered program
would have to reconstruct the spelling of each operation.

## Decision

Use the compiler lexer to locate tokens. Copy their source bytes and
format the whitespace between them. Indent each level by four spaces.
Use the parser's type references to distinguish `Buffer<A>` from a
comparison like `i < n`. The lexer decodes `b"\n"` and
`b"\x0a"` to the same value and skips line comments. Printing token
values would lose the author's choice of escape and every comment.

```sh
rg -n 'fn lex|starts_with\("//"\)|Token::Bytes' src/adr_0062_parser_architecture/lexer.rs
rg -n 'statement_line|policy::expectation|expected.insert' src/adr_0231_default_lints.rs
```

Preserve LF and CRLF at each line break, including whether the last
line has a terminator. The [lint checker](../../src/adr_0231_default_lints.rs)
matches a `// lint-expect` comment to a finding on the statement that
starts the next line. Inserting a blank line there would invalidate
the exception. Keeping line breaks also leaves long lines and compact
function bodies for the author to split.

The [source parser](../../src/adr_0350_source_formatting/source/parse.rs)
checks module syntax without opening imported files. It blanks module
headers, imports and path prefixes at their original byte offsets so
the declaration parser can check the rest and report original locations.
This lets a developer format a single module outside its package. A
change to import syntax must also update this parser.

## Command

`alunan fmt FILE` selects one regular `.alu` file. With no file, use
the current package or the members at a workspace root. Select one
member with `-p NAME` or `--package NAME`, or all with `--workspace`.

Follow `mod` declarations from each selected library, binary and
[test suite](0340-package-tests.md). A direct `tests/matcher.alu`
belongs to the package. A fixture in `tests/data/` stays untouched
unless a module declaration selects it.
For example, `rg -n 'mod frames' examples/websocket/src/lib.alu` explains
why formatting the WebSocket package includes
[`frames.alu`](../../examples/websocket/src/frames.alu).
Skip unrelated files and dependencies. Reject symlinks in package
source paths. Leave the lockfile alone.

Parse every selected source before writing any file. Use
[`alunan check`](0058-tooling-defaults.md) for type and ownership checks.
Stage changed files beside their originals and rename each separately.
A parse error leaves the entire selection intact. If a rename fails,
earlier renames still stand.

`alunan fmt --check` prints each path that would change once on standard
output, in path order. It writes no files and exits with status 1 for
differences and 0 for clean input. Both modes exit with status 2 on
an error.

## Checks

Run `cargo test --locked --test fmt`. The [command tests](../../tests/fmt.rs)
compare grep output, check the WebSocket library and compare generated
C for a record with field shorthand and a match with an integer range.
They format disposable copies.
