# 0058. Make correctness the default in Alunan tools

Status: Accepted

## Context

Can a release build let the grep matcher print a debug line even
though its signature promises no effects?

```sh
rg -n 'fn (matches|report)|needs Output|Output\.line' examples/grep.alu
```

In the [pilot](../../examples/grep.alu), `report` declares `Output`
and calls `Output.line`. The signature of `matches` has no `needs`
clause. Follow any helper it calls to locate the source of a write.
A reader should be able to trust the [effect declaration](0007-explicit-effects.md)
without looking up build flags or CI settings.

## Decision

Run all required checks by default. Use [`alunan check`](0057-contract-diagnostics.md)
locally and in CI. Apply the same rules before building or running a
program, even when the user skips the separate check command. Reuse
[valid results](0037-incremental-compilation.md) to avoid repeated work.

For the same source, dependencies, toolchain and target, changing the
optimization level or diagnostic format must leave the language checks
unchanged. A user can still choose a different target. A narrower
target can change which [integer operations](0041-indexing-and-arithmetic.md)
the compiler can prove safe.

Prefer one default when the tool has enough information to choose.
Before adding a setting, give a concrete task that needs the choice.
Keep options that explain a decision separate from the rules that
determine it. For example, a developer can request a [cache trace](0037-incremental-compilation.md)
without changing which checks must pass.

## Checks for the prototype

Add a call to a helper that requires `Output` inside `matches`. Reject
the call during checking and before execution, even if an optimizer
could remove it. Point to the call and the helper's declaration.
Repeat with an empty cache. Restore the original matcher and accept
the write in `report` with the same defaults.

A successful check covers the language rules. A matcher that always
returns `false` can satisfy its signature. Keep the [grep behavior
tests](../grep.md) to catch that mistake.

## Compiler evidence

Run `cargo test --locked -- tooling_defaults native_grep_matches incremental_edits`.
The [edit test](../../tests/incremental.rs) adds a helper that needs
`Output` and calls it in `if false` inside `matches`. Check, run, build
and both dumps produce identical diagnostics with a warm or empty cache.
The diagnostic identifies the call, the helper's declaration and the
caller's missing permission. Restoring the pilot reuses the saved arithmetic
proofs and prints both matching lines.

The [native comparison](../../tests/native_grep.rs) builds grep with
the default `-O2` and compiles the checked C dump separately at `-O0`.
Both builds agree with system grep on 14 byte streams and with the
interpreter on six argument cases. The experiment adds no compiler option.
