# 0062. Generate the parser from a checked-in grammar and require semicolons

Status: Accepted

## Context

Does `Output.line(line)?;` return a value from `report`? What happens
if the writer fails?

```sh
rg -n 'Output\.line|Ok\(true\)' examples/line.alu
rg -n 'Block:|Item:|Simple:|PostfixKind:' src/adr_0062_parser_architecture/grammar.lalrpop
rg -n 'Kind::Try|Statement::Tail|Exit::Propagate' src/adr_0036_compiler_architecture/lower.rs
```

The `?` applies to the completed call. Follow [lowering](../../src/adr_0036_compiler_architecture/lower.rs)
to see the two exits. A failed write returns its error immediately.
On success the statement produces `Unit` and execution reaches `Ok(true)`.

## Decision

End simple statements with `;`. A final expression without a semicolon
supplies the block's value. Newlines are whitespace. A line comment
ends at a newline.

```alunan
fn report(line: Bytes, pattern: Bytes) -> Result<Bool, WriteError> needs Output {
    if !matches(line, pattern) {
        return Ok(false);
    }

    Output.line(line)?;
    Ok(true)
}
```

- Terminate bindings, assignments, explicit returns, `discard` and
  expression statements. The [streaming draft](../../examples/grep.alu)
  also terminates `break`, scheduled cleanup, aliases and bodyless effect
  operations.
- A standalone `if` or loop ends at its closing brace. A binding whose
  initializer is an `if` still ends in `;`.
- A semicolon grants no permission to ignore a result. The
  [unused value check](0010-discard.md) rejects `Output.line(line);`.
  Propagate, consume or explicitly discard the result.

## Parser architecture

1. Generate the parser with LALRPOP during the [Cargo build](../../build.rs).
   Keep [one grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
   for the compiler in Git. Cargo owns the generated tables.
2. Keep the [lexer](../../src/adr_0062_parser_architecture/lexer.rs) in
   Rust. Give tokens byte ranges. Diagnose unknown characters at their
   original positions and advance past them.
3. Build a syntax tree with names and source ranges. [Resolve signatures](../../src/adr_0036_compiler_architecture/resolve.rs)
   after parsing. The same grammar recognizes `needs Output` and
   `needs Diagnostics`. Resolution checks whether each effect exists.
   Keep [the typed graph](0036-compiler-architecture.md) independent of LALRPOP.
4. Recover at a semicolon or the next function declaration. Use partial
   trees to report more errors. Any lexical or syntax error stops
   [both commands](0058-tooling-defaults.md) before execution.
5. Start with [whole-file parsing](0037-incremental-compilation.md).
   Defer a separate editor grammar until an editor needs one. Run any
   future editor parser against the compiler's valid and invalid examples.

## Tradeoffs and checks

Semicolons let a reader find the end of a multiline statement. A search
for `)?` alone misses calls with whitespace before `?`. Follow the
expression back to the preceding call when the operator starts a line.

A grammar change appears in one place. Tracing a recovery decision
through generated tables takes more work. The [comparison](../research/parser-architecture.md)
also found higher parsing and rebuild costs for the matcher.

The [parser tests](../../src/adr_0062_parser_architecture/tests.rs)
damage adjacent statements, insert an unknown character and omit a
closing brace. Each case must preserve the next function. The
[command tests](../../tests/cli.rs) require identical errors and no
output from either command. The five unsafe matcher edits still fail
at the original operations.

## Parsing a match arm

Search for `ArmBody` in the [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop).
After `=>`, accept an expression or a [braced arm](0020-pattern-matching.md#braced-arms).
A single expression becomes the arm's tail. Inside braces the usual
statement separators apply. Separate arms with a comma. The final
comma is optional. Run `cargo test --locked match_block` to check
recovery after a malformed binding in each arm.

## Parsing a conditional initializer

Search for `InitialValue` in the [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop).
Both forms of `let` accept `if condition { ... } else { ... }` followed
by a semicolon. A final conditional in a block has no semicolon.
The syntax tree distinguishes an empty `else {}` from an omitted
`else` so [value checking](0016-typed-blocks.md#conditional-initializers)
can account for both branches.
