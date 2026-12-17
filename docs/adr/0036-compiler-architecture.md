# 0036. Check and interpret the same control-flow graph

Status: Accepted

[Proposed ADR 0254](0254-mlir-backend.md) would test a second lowering
after checking. The interpreter and Lean exporter would still read the
same Rust graph.

## Context

Can a failed write skip the release of `pending`? Run this search
against the [grep pilot](../../examples/grep.alu).

```sh
rg -n 'fn (search|report)|defer|Output\.line|report\(|Buffer\.free' examples/grep.alu
```

Follow `Output.line(line)?` out of `report`. Both calls to `report` in
`search` use `?` after the same [`defer`](0052-defer.md). Check the
braces to see which exits run the release. A diagnostic should point
to the declaration and the exit even after the compiler has replaced
`?` with a branch.

## Decision

Start with one Rust crate for the compiler and its command line.
Use private modules for the graph, checks, interpreter and diagnostics.
Split out a crate when a second consumer needs an independent interface
or measurements justify a separate build. The [data structure experiment](../research/compiler-data.md)
tests libraries for storing blocks and reporting errors.

Build the syntax trees for `matches` and
`report` in Rust as planned in the [complexity audit](../complexity-audit.md#smallest-implementation-sequence).
Use the same tree format when the parser reads Alunan files. Keep the
source location of each operation and the origin of each generated branch.

1. Collect names and resolve signatures before checking bodies. At a
   call, use the declared types, effects and contracts. Check every
   implementation against its declaration, including private helpers.
2. Translate each function into one graph of typed locals and blocks.
   Give each block a list of operations and one ending, such as a
   branch or a return. Resolve `?`, early returns, loops and
   short-circuit conditions here. Retain moves, borrows, effect requests
   and allocator identities.
3. Check required effects against `needs` before optimizations can
   remove a call. Check the effects of each installed handler,
   including any [allocation](0004-allocation.md). Track live borrows,
   outstanding owners and known bounds along the edges. At a join,
   use only guarantees that hold on every incoming path. Reject an
   exit if any path leaves an owner unaccounted for. Reject operations
   the prototype cannot check.
4. Give the interpreter only checked functions. Follow the same branches
   the checker saw. Supply a blocking or in-memory writer as an ordinary
   argument inside the interpreter.

Here is a possible compiler dump for `report`. Each label names a block.

```text
entry     if matches(line, pattern) then write else miss
miss      return Ok(false)
write     result = request Output.line(line)
          case result of Ok(()) -> hit, Err(e) -> failed(e)
hit       return Ok(true)
failed(e) return Err(e)
```

In `search`, a failed call to `report` returns `Err(e)`. Put the
scheduled `Buffer.free(move pending, alloc)` on both the error and
success paths after the last borrow. Keep the source location of
`defer` on each call. If the declaration is missing, reject the leak.

## Why this much machinery?

An interpreter can walk the syntax tree directly. The cleanup checker
would then need its own account of which paths reach the release.
A shared graph costs one translation and a mapping back to source.
It gives both consumers one answer about where a failed call goes.
Keep a text dump with source locations so a reader can check that
translation against the original function.

[Mojo, Rust and Swift](../research/compiler-architecture.md) check
lifetimes while the compiler still knows which operations borrow or
consume a value. Use ordinary Rust enums and vectors for this first
graph. Revisit MLIR when an existing transformation can do useful work
on the pilot. [ADR 0038](0038-cache-lifetime.md) covers disk caching.
[ADR 0039](0039-native-backend.md) selects C11 and Clang for the first native backend.
This decision adds no language syntax.

## Checks before expanding the compiler

- Run the actual byte loop. The `&&` guard must protect both indexed
  reads. Reject an unproved bound at the access. Check each
  [intermediate offset](0041-indexing-and-arithmetic.md) for overflow.
- Add a helper that writes or allocates inside `matches`. Reject the
  call and trace the requirement to its source. Replace the writer
  in `report` without changing the matcher. Force the first of two
  writes to fail and observe no second request.
- When the parser can read `search`, inject a write failure on a split
  line. Expect one final `Buffer.free`. Move the `defer` below the
  loop. Require a diagnostic naming the owner, the failing call and
  the skipped declaration. Move `pending.clear()` before the last
  use of `line` and require a borrow error.
- For [compile-time evaluation](0003-compile-time-evaluation.md),
  reuse the interpreter with literal inputs, no declared effects and a
  step limit. Compare the result against ordinary execution.
