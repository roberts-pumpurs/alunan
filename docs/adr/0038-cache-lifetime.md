# 0038. Reuse a disk cache across standalone compiler commands

Status: Accepted

## Context

An agent switches branches while an editor still shows the old
`matches`. Which definition does a terminal build use?

```sh
rg -n 'fn matches|matches\(|validPattern' examples/grep.alu
```

Follow both callers in the saved file. A prefix edit changes which
lines grep prints and which patterns it accepts. The search tells a
reader what the next command must compile. To see which checks the
compiler reused, read the [query trace](0037-incremental-compilation.md).

## Decision

Each command reads the saved checkout, reuses valid results from a
local disk cache, reports its result and exits. Salsa tracks queries
within the process. No compiler process stays alive between commands.
Leave watch mode and a shared daemon out of the design.

Keep the cache disposable and separate for each worktree. Deleting it
must leave diagnostics, exit status and program behavior unchanged.
Treat missing, incomplete, incompatible or unreadable entries as
misses. Publish complete entries atomically. If the compiler cannot
write the cache, finish the command without saving the result.

Validate entries against the inputs the query read. For example, a
[refinement check](0034-general-refinements.md) can depend on the
function body, contracts, predicate implementations, target arithmetic
and proof budget. Include the checker and cache format versions.
Use identities that survive a restart. A numeric declaration ID can
refer to a different function in the next process.

## When to reconsider

The [session experiment](../research/compiler-sessions.md) found no
speedup from saving seven small queries to disk. Measure complete
commands with and without disk reuse to choose which results to save.
Revisit the process architecture only if a real workflow misses its
performance goal and measurements show that a different architecture
would solve the bottleneck.

## Checks

- Switch branches and back. Include a deleted import and an edit that
  preserves file size and modification time. Compare each result with
  a clean build of the saved checkout.
- Run two commands in one checkout and in separate worktrees. Interrupt
  a cache write. Repeat with a read-only cache and after a compiler
  upgrade. Each command must still produce the clean build's answer.

## Edits that preserve a proof

Run `cargo test --locked -- disk_cache_ignores_function checked_open_line_shifts`.
Inserting `fn unrelated() -> Bool { false }` before grep used to rerun
the checks for `main` and `search`. Only `matches` reused its proof.
All three now reuse their proofs. The arithmetic checker compares calls
to the same helper. Number helpers in order of first use within each
body, sharing the numbers between bounds and ordinary calls. Changing
[one call](../../tests/programs/observed-call-wrong.alu) still invalidates
the proof that the two results agree.

A comment before [a checked open](../../tests/programs/checked-open.alu)
also used to invalidate the proof for `main`. Keep the directory argument's
location in a side table keyed by the instruction's destination. Removing
a guard still reports the directory on the current line. The compiler
checks path predicates on every invocation.

## Borrow conditions

Recompute live loans and candidate conflicts. Save only successful
[numeric exclusions](0054-borrow-conditions.md) under a separate key
from whole-body arithmetic proofs. Both keys include the compiler,
target word size and proof budget. A hit skips a solver call. The
[edit measurements](../research/refinement-borrows.md#reusing-numeric-borrow-proofs)
cover a changed guard and a changed byte with the same destination.
