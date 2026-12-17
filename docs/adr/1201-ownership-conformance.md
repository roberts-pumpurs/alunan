# 1201. Check ownership at the transfer, the last use and the exit

## Why can the store read `entries` after `defer Sequence.free(move entries, alloc)`?

```sh
rg -n 'fn rebuild|&mut entries|move entries' examples/store-index/src/lib.alu
rg -n 'rebuild\(|defer Sequence|entries\.items' examples/store-index/tests/growth/src/main.alu
rg -n 'moves::check|cleanup::check|loan_analysis::check' src/adr_0036_compiler_architecture/mod.rs
rg -n 'Statement::Defer|ReserveRelease|cleanup_result|self.cleanup\(0, true' src/adr_0036_compiler_architecture/lower.rs
rg -n 'fn cleanup\(|self.releases.len|release.operation' src/adr_0036_compiler_architecture/lower/buffers.rs
```

In [`rebuild`](../../examples/store-index/src/lib.alu), `put` borrows the
sequence. If `put` fails, `rebuild` frees the sequence before it returns
the error. On success, `Ok(move entries)` transfers the sequence to the
[caller](../../examples/store-index/tests/growth/src/main.alu).

Both functions contain `move entries`. Read the start of the statement
to tell when the move happens. In `exercise`, `defer` reserves the move.
The calls to `entryAt` and `lookup` can still borrow the
[initialized entries](0380-typed-sequences.md). Follow each `return`
after the declaration to the same release, even if a lookup fails.

## Decision

Pair the [ownership rules](../reference/ownership.md) with
[executable cases](../../tests/conformance/ownership/run.py) under
[reference version 1](1200-language-reference.md). Keep the source
of each rejected edit next to the expected [diagnostic](0700-check-diagnostics.md).
An error at a different operation can hide a broken ownership check.

The [compiler](../../src/adr_0036_compiler_architecture/mod.rs) checks
[moves](../../src/adr_0013_moves_and_copies.rs),
[outstanding owners](../../src/adr_0014_explicit_cleanup.rs) and
[loans](../../src/adr_0060_loan_analysis.rs) separately.
Follow `Op::ReserveRelease` and `Op::Free` in the owner check.
Both require a live owner. Only the free removes it.
The [lowering pass](../../src/adr_0036_compiler_architecture/lower/buffers.rs)
places releases in reverse order on the exits that need them.
Searching for a free in the caller finds the declaration once.
To find all the calls, follow the exits in the [checked graph](0036-compiler-architecture.md).

## What changes if the two releases trade places?

```sh
rg -n 'acquire\(|defer String.free|return Ok|pool.reset' tests/conformance/ownership/cleanup.alu
alunan dump-ir tests/conformance/ownership/cleanup.alu | rg 'fn |String.free|String = |return '
rg -n 'Op::Free' src/adr_0036_compiler_architecture/interpret.rs src/adr_0039_native_backend/mod.rs
rg -n 'build_probe|mutant|ARENA_ORDER|count_arena_release' tests/conformance/ownership/cleanup.py tests/native_arena.c
```

In [`show`](../../tests/conformance/ownership/cleanup.alu), follow the two
locals extracted from fields `.0` and `.1` of the pair. Both successful
returns free field 1 before field 0. Swapping the declarations reverses
the calls. On a failed second allocation, only `acquire` frees a string.
Follow the error edge of its second `try` to the release of `first`.

The swap preserves every output byte and exit status. The
[fixed arena](../../src/adr_0039_native_backend/arena.c) reclaims space
at reset, so a later successful allocation cannot tell us the order either.
Use the [native test allocator](../../tests/native_arena.c) to match
each released pointer to its original request before reset.
This ties the probe to the arena code in the generated C.
If that code changes, check where [`build_probe`](../../tests/conformance/ownership/cleanup.py)
inserts the counters. Run the unmodified native executable and the
interpreter separately to check the command's output and status.
The [interpreter command](../../src/adr_0000_first_compiler.rs) supplies
its own allocator. The graph shows the order it receives, but the command
does not report which releases it executed.
