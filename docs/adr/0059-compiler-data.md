# 0059. Store compiler facts separately from the program

Status: Accepted

## Context

Why is `pattern[i]` safe in grep? Where would a missing `Output`
declaration cause an error?

```sh
rg -n 'fn (matches|report)|i < pattern.len|pattern\[i\]|i \+=|Output\.line' examples/grep.alu
```

Follow the true branch of the left operand of `&&`. It establishes
the bound for that read. The increment changes `i`, so the next
iteration must establish the bound again. In `report`, follow the
write to the signature. The call requires `Output`. The adjacent
`?` handles a different concern, the write error.

## Decision

Use the following choices in the [single Rust crate](0036-compiler-architecture.md).

1. Use `la-arena` for function-local tables. Give blocks and locals
   distinct index types. Keep an index with its owning body. Two
   different functions can both have block zero.
2. Use `codespan-reporting` to render structured errors. Record the
   source site of each operation, including branches introduced by
   lowering. Resolve sites to current byte ranges when rendering.
3. Use Rust enums for resolved types and instructions. Keep declared
   effects and contracts in signatures so a caller can check a call
   without inspecting the implementation.
4. Store ownership, loan and refinement facts in separate analysis
   tables over the same graph. Record facts at block entry, update
   them through instructions and distinguish outgoing edges. At a
   join, keep every possible loan. A bound that justifies a read
   must hold on every path reaching that read.
5. Keep [Salsa queries](0037-incremental-compilation.md) at function
   boundaries. Reuse an analysis while its inputs remain valid.
   Keep the source locations separate so a line shift can reuse a
   result and still produce a correct diagnostic.

The [Polonius investigation](../research/polonius.md) led to its
use as a [reference for tests](0060-loan-analysis.md). The [Rust
prototype](../research/borrow-constraints.md) tested Z3 on grep's
arithmetic. [ADR 0061](0061-constraint-checking.md) adopts Z3 for
unresolved mathematical questions.

## Costs and checks

Separate tables require another lookup to explain a decision. A
diagnostic should connect the access to the relevant guard or loan
and its later use. A reader should be able to follow those locations
in the original source.

Run the [storage and diagnostic experiments](../research/compiler-data.md).
Check that a local cannot index a block table. Redirect the false edge
of the guard to the read and reject it. Insert a line above `report`
and verify that the error still marks the call and its declaration.

## Finding the current source range

Search for `body.sites[` to find where a checker or emitter looks up
an instruction or exit. Each function owns its table. A generated tail
call update uses the site of the call. Instructions in a specialization
of the library's `finish` point to the caller's expression.

The [storage comparison](../research/compiler-data.md#source-ranges-in-the-lowered-graph)
led to a search of the eight most recent ranges. Several operations can
share one range. A site identifies a location within the current body.
Keep instruction identity separate when caching a result across edits.
