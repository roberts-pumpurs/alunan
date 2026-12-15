# 0062. Generate the parser from a checked-in grammar

Status: Proposed

## Context

Does the `?` in `Output.line(line)?` apply to the call or to its argument?
Could it appear on the next line?

```sh
rg -n 'Output\.line|needs Output' examples/line.alu
rg -n 'Postfix|questions|Line:' docs/research/parser/src/pilot.lalrpop
rg -n 'Kind::Try|Exit::Propagate' src/adr_0036_compiler_architecture/lower.rs
```

The [experimental grammar](../research/parser/src/pilot.lalrpop) attaches
`?` to the completed call. Follow the [lowering code](../../src/adr_0036_compiler_architecture/lower.rs)
to see when failure returns from the function. The [current parser](../../src/adr_0036_compiler_architecture/parse.rs)
accepts a newline before `?`. The experiment rejects it. A reader needs
one place to look up that rule.

## Proposal

1. Keep one authoritative grammar in the compiler's Rust module for this
   ADR. Generate the parser with LALRPOP during the Cargo build. Review
   grammar changes and Rust actions in Git. Leave generated tables in
   Cargo's build directory.
2. Keep the lexer in Rust. Give tokens byte ranges and preserve line
   breaks so the grammar can decide where a statement ends. Report an
   invalid character at its original range and advance past it.
3. Build a syntax tree with names and source ranges. Resolve types,
   effects and calls after parsing. For example, the grammar accepts
   `needs Output` and `needs Diagnostics` by the same rule. Resolution
   checks whether the effect exists. Keep [the typed graph](0036-compiler-architecture.md)
   independent of LALRPOP.
4. Recover at explicit boundaries such as a statement end or the next
   declaration. Use partial trees to report more errors. Any lexical
   or syntax error must stop [both commands](0058-tooling-defaults.md)
   before execution, even if recovery produced a tree.
5. Start with [whole-file parsing](0037-incremental-compilation.md).
   Defer a separate editor grammar until an editor needs one. If we
   add one, run both parsers against shared examples.

## Open syntax question

I recommend one statement per line in a block. Allow a final expression
before `}`, multiline signatures and line breaks inside a call's argument
list. Keep a postfix `?` on the same line as the value it applies to.
With these rules, a reviewer can search for `\)[ \t]*\?` to find propagation
from calls even when the arguments span lines.

This would change some [one-line test programs](../../src/adr_0036_compiler_architecture/tests.rs).
Decide the separator rule explicitly before changing them. The generator
does not require this choice.

## Checks before switching

The [experiment](../research/parser-architecture.md) recognizes the full
grep draft. The production parser still has to build the tree consumed by
the compiler. Compare both parsers on the runnable matcher, including
the order of operations in `i < pattern.len() && line[start + i] == pattern[i]`.
Preserve the five failing safety checks and their source ranges.

Damage two adjacent statements in `report`. Point to both errors, find
`matches` and reject the file without writing a byte. Repeat with an
unknown character and a missing brace. Check that the normal command
reports a helpful expectation instead of a list of possible tokens.

A handwritten parser keeps recovery decisions next to the code that
makes them. Generated tables make those decisions harder to trace and
add a build step. Compare clean builds, grammar edits and parsing time
with equivalent trees before switching. Remove the superseded parser
once the replacement passes the agreed cases.
