# 0000. Build the first compiler in Rust and use grep as the pilot

Status: Accepted

## Context

Alunan needs a program that exercises its type system and makes memory use
visible. A search tool reads data, tests it and writes selected lines. A
matcher can work on bytes it receives. A reader that encounters a long line
has to decide where to store it.

## Decision

Write the first Alunan compiler in Rust. Write the pilot grep in Alunan.
Its [first milestone](../grep.md) reads standard input and prints lines
that contain a literal pattern.

Use the first prototype to test typed effects. Pass allocators as explicit
arguments so the caller chooses where memory comes from. The compiler
[checks whether a call can allocate](0004-allocation.md).

Keep Alunan programs in ordinary text files under Git. The compiler may
produce a content-addressed database as a build artifact. A clean checkout
with the same toolchain and dependencies must work without that database.

## Consequences

- A developer or an agent can edit, review and merge source with existing
  tools. A change that exists only in the database disappears on a clean build.
- Rust manages memory inside the compiler. Alunan still needs rules for who
  owns an input buffer, when it can be reused and what happens if it fills up.
- The pilot must put search logic in Alunan. Calling a Rust grep library for
  the search would tell us little about the language.
- Compare the pilot with grep and ripgrep on the features they share. Full
  ripgrep compatibility remains outside this decision.

The [development plan](../README.md) lists the experiments and the decisions
that remain open.
