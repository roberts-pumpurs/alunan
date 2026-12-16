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

## Interrupted writes and branch switches

Run `cargo build --locked --release` and
`python3 docs/research/pilot/cache_interrupt.py` as an ordinary user
on arm64 macOS. To check a compiler upgrade too, pass the current
executable and a previous executable as the two script arguments.

The script limits regular file writes to 16 bytes in one compiler
process. The kernel sends `SIGXFSZ` halfway through a 32-byte proof
receipt. The process leaves a temporary file. Only a complete receipt
published under the expected key counts as a hit. No reader needs to
delete another writer's temporary file.

With the proof directory set to mode 0555, both checks ran and both
writes failed. Restoring write access let the next check save both
proofs. The following invocation reused both. Switching a temporary
Git repository to [the past-end read](../../tests/programs/guarded-byte-past-end.alu)
produced the bounds error. Switching back reused both proofs.
All 12 comparisons of status, stdout and stderr with fresh caches
agreed across `check`, `run` and `build`. The script runs both native
outputs for each successful build. Upgrading the compiler from
`73acd2a` to `37c97ee` recomputed both proofs once.

## Mutual tail calls

In [the valid program](../../tests/programs/mutual-tail-redirect.alu),
`relay` passes `n` to `step`. In [the edit](../../tests/programs/mutual-tail-redirect-cycle.alu)
it passes the same argument to `start`. The arithmetic proof still
holds. The new cycle between `start` and `relay` can run forever.

Save one byte per mutual tail call in block order. A zero records
a strict decrease. A one means the counters can stay equal. Include
these bytes in the receipt digest. Reject a receipt with changed
bytes or a different number of calls. On a hit, read each destination
and source location from the current body. Check for cycles among
the calls that can pass equal counters.

Run `cargo test --locked mutual_tail`. The [edit comparison](../research/termination.md#reusing-local-decrease-proofs)
checks the diagnostics against a fresh compiler cache after each change.

## Required evaluations

The [compile-time evaluator](0003-compile-time-evaluation.md) stores
one scalar per successful request. Its key includes the definition
address, literal inputs and work limit. A digest covers the key and
the entire answer. Run `cargo test --locked comptime` for renamed
helpers, changed inputs, imported dependencies and damaged entries.
