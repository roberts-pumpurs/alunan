# Ownership correctness roadmap

Can a program read a saved view after its owner changes hands? Who
releases each allocation if the second write fails? Start with two
programs that make those questions concrete.

```sh
rg -n 'let line|match &mut|let p|match move|release|Stdout' tests/programs/selected-storage-mut-result.alu
rg -n 'acquire|errdefer|reverse|move |defer |Stdout' tests/programs/buffer-pair.alu
```

In [the first program](../tests/programs/selected-storage-mut-result.alu),
follow `line` through `p` and `r` to `result`.
Moving the print below the consuming match must fail. In
[the second program](../tests/programs/buffer-pair.alu), `reverse` changes
the order of the owners. Follow the bindings in
`send` to see which allocation each deferred call releases.

## Current coverage

Run `cargo test --locked ownership_model -- --nocapture`. The
[cleanup tests](../src/adr_0004_allocation/tests.rs),
[field tests](../src/adr_0060_loan_analysis.rs) and
[range tests](../src/adr_0055_disjoint_borrows.rs) use the interpreter on
every host. The [native tests](../tests/native_grep.rs) also run on arm64
macOS with Clang's AddressSanitizer and UndefinedBehaviorSanitizer.

| Model | Accepted | Rejected | Executions per engine |
| --- | ---: | ---: | ---: |
| [Two field choices](../tests/support/field_loans.rs) | 304 | 208 | 1,216 function calls |
| [Borrowed result in a loop](../tests/programs/selected-storage-loop.alu) | 6 | 6 | 18 command runs |
| [Two cleanup obligations](../tests/support/cleanup.rs) | 9 | 135 | 45 command runs |
| [Split and recover a pair](../tests/programs/finish-split.alu) | 4 | 15 | 48 command runs |
| [Nested slice aliases](../tests/support/nested_ranges.rs) | 84 | 21 | 84 function calls |

The tests predict the verdict from the source choices before the
compiler builds its graph. Both engines matched the expected output
for every legal case. Next, check which allocator releases each block
when a buffer grows or a replacement allocation fails.

## What counts as a failure

- **Unsafe acceptance.** If any feasible path uses invalid storage,
  conflicts with a live loan or loses a cleanup obligation, reject
  the program before execution. Fix these cases first. Keep the
  smallest failing source and a legal edit that exercises the same rule.
- **Incorrect rejection.** If the program satisfies the documented
  rule and its required proof is available, check where the compiler
  lost that fact. Preserve the rejection of a nearby conflicting edit.
- **Unsupported case.** Record the missing rule or proof separately.
  For example, a pair with two allocator identities needs more type
  information. Keep the conservative diagnostic until the compiler can
  check both identities.

Keep a reproducer for any compiler panic, stale cache verdict or
disagreement between the engines. A syntax error or an
unrelated diagnostic cannot satisfy an ownership test.

## Verification order

Start with the [compiler passes](../src/adr_0036_compiler_architecture/mod.rs).
Search for `moves::check`, `cleanup::check`, `loan_analysis::check` and
`enforcement::erase`. Each check must see the operations it needs before
erasure. The interpreter and native compiler share this graph, so agreement
between them can miss a lowering error.

### 1. Track live storage through branches

- [x] Enumerate both outcomes of two field choices. Vary shared and
  exclusive access, `if` and `match`, the identity of the guard and
  the order of a clear and the last read of a subslice. Compute the
  expected verdict from all four Boolean assignments.
- [x] Compare the output of each legal choice with the model in the
  interpreter and in native code with address and undefined behavior
  sanitizers. Check the saved bytes and the contents of both fields.
- [x] Extend the same comparison to a borrowed result, a method
  returning a view and a loop that renews its selection. Move the
  enclosing owner on each side of the final read. Require the error
  to identify the loan, the conflicting access and the later use.

Each choice has four ways to assign two fields to two branches.
The reader has two spellings for the branch and two access modes.
The writer has two branch spellings and can reuse the reader's
Boolean or test an independent one. That gives 16 readers and 16
writers. Trying both statement orders gives 512 functions. A write
before the last read conflicts if any assignment selects the same
field. For every rejection the test checks the field at the borrow
and at the conflict, plus the later read.

In [the loop](../tests/programs/selected-storage-loop.alu), follow
`Ok(r)` through `choose` to `part`. Each iteration creates a new pair.
The test tries both field orders with a shared or exclusive result
borrow. An exclusive borrow also permits a method with exclusive
field access. Each variant runs for zero, one and two iterations.
Moving the print past `match move result` must point to the first
`Ok(r)`, the move and the print.

Apply [ownership](adr/0012-ownership.md), [field permissions](adr/0023-mixed-field-borrows.md),
[return sources](adr/0024-permission-aliases.md) and
[conditional borrows](adr/0053-conditional-borrows.md). Across a call,
use every source in the signature even when the implementation happens
to choose only one.

### 2. Account for each owner on every exit

- [x] For two buffers, vary the cleanup scheduled before a fallible
  call and the final move on success. Count each owner's obligations
  separately on success and on the early return. Reject a missing
  release, a second move or a competing reservation.
- [x] Give the two allocations distinct identities. Compare releases
  in order after success and failure at each allocation and write.
  Check the caller and the consuming helper together.
- [x] Extend the model to struct splits, pairs, error payloads and
  recovery through `finish`. Include a later argument that exits before
  a consuming call starts. Check both the old and new bindings.

Before either allocation, the function can schedule `defer`, schedule
`errdefer` or leave the buffer unscheduled. After both writes succeed,
it can keep the binding, free it, transfer it to a helper or attempt
that transfer twice. The model checks all 12 choices for each buffer against all
12 for its sibling. Each binding must move once on every exit.
The interpreter identifies the buffers by their distinct bytes.
The [native test host](../tests/native_host.c) checks the released
pointer against the original allocation request. Both tests compare
the output, exit status, request count, write count and release order
on success and on each of four failures.

In [the transfer test](../tests/programs/finish-split.alu), `pack`
splits a row and returns a pair. Search for `consume` in both the
success arm and the `FinishError.Cleanup` arm. Each arm receives the
same two owners. The test varies the pair order and the order of the
two deferred releases independently. Each variant runs with both
close outcomes, with and without a failure at each allocation or write.
The first write can exit before the transfer. The two later writes
discard their errors, so both releases must still run.

The rejected edits include a call to `pack(move row, Stdout.line(b"ready")?)`.
If the write fails, `pack` never receives the row. The original buffer
bindings have already moved. Without their stale `errdefer` calls, the
checker must still report the stranded row at `?`.

Follow [moves](adr/0013-moves-and-copies.md), [cleanup](adr/0014-explicit-cleanup.md),
[work and cleanup errors](adr/0018-finish.md), [cleanup ownership](adr/0019-cleanup-ownership.md),
[patterns](adr/0020-pattern-matching.md), [remainders](adr/0021-typed-remainders.md),
[`errdefer`](adr/0051-error-cleanup.md) and [`defer`](adr/0052-defer.md).
A failed append leaves the caller responsible for the original buffer.
Only successful allocations create a block for the host to release.

### 3. Check ranges, resource lifetimes and control flow

- [x] Compare [nested slices](../tests/support/nested_ranges.rs) with
  the bytes of `abc`. The 35 combinations of outer and inner ranges
  include empty slices. For each of three writes, reject exactly when
  the saved alias contains that byte. Check the alias and the full
  array after every legal write. Run `cargo test --locked disjoint`
  and `cargo test --locked slice_results` for adjacent ranges, empty
  views that outlive their storage and returned slices. See
  [ranges](adr/0055-disjoint-borrows.md) and [slice results](adr/0056-slice-results.md).
- [x] Compare the [loop and its unrolled forms](../src/adr_0060_loan_analysis/reference.rs)
  with `cargo test --locked polonius_matches`. Read a view and clear
  the buffer zero, one or two times. Only the second read of a reused
  view conflicts. A fresh borrow each time succeeds. All three Polonius
  algorithms agree with Alunan on the borrow and the conflicting clear.
  This comparison covers [loans](adr/0060-loan-analysis.md) without
  numerical [guards](adr/0054-borrow-conditions.md) or partial writes.

| Boundary | Evidence required |
| --- | --- |
| [Allocators](adr/0027-allocator-identity.md) and [resource effects](adr/0028-resource-effects.md) | Check growth, failed replacement, swap and reset. Verify the allocator of every release and reject escaping an arena through a returned view or callback. |
| [Files](adr/0029-scoped-io.md) and [grants](adr/0031-grant-identity.md) | Count opens, transfers and closes by handle on both close outcomes. Reject a second close and a handle that escapes its grant. |
| [Handlers](adr/0063-stateful-handlers.md), [panic](adr/0048-panic-recovery.md) and [raise](adr/0049-typed-raise.md) | Exercise a captured loan, callback and nested catch. Verify which scope each exit leaves and observe releases before control reaches the handler. |
| [Permanent handoff](adr/0046-never.md) and [abort](adr/0047-abort.md) | Require transfer or release before a permanent handoff. Verify that only process abort skips scheduled cleanup. |

### 4. Audit coverage and check a formal model

Mark a rule verified only for a stated set of programs. Record the
source operation, the expected verdict and the observable result for
each legal path. Keep [memory safety](adr/0011-memory-safety.md)
open wherever the model still excludes an operation.

- [ ] Inventory every operation and exit in [the typed graph](../src/adr_0059_compiler_data.rs).
  For each that reads, changes or transfers storage, trace lowering,
  the relevant checks, erasure and both engines. Record a source case
  for each effect and investigate any missing case.
- [ ] For each family, break a valid program and then restore it.
  Require the same diagnostic and source locations with a warm and
  empty cache across `check`, `run` and `build`. Use the
  [incremental tests](../tests/incremental.rs) and
  [program corpus](research/pilot/corpus.py). The `ownership_model`
  tests now replay a move before the last read, a lost cleanup payload
  and a write into a nested slice. They compare diagnostics across
  commands and rerun the restored sources.
- [ ] Start the [formal proof experiment](../IDEAS.md#formal-proofs)
  with one allocation, two bindings and one shared view. Define how
  borrow, last use, move, release and exit change the state. Prove
  that each permitted step preserves exactly one owner per live
  allocation and that a live view always refers to live storage.
  Remove one precondition and require a counterexample. Document
  how each step corresponds to the compiler before extending the
  model to joins.

Record the command that checks each rule. A proof about a model
applies to the compiler only if lowering preserves the assumptions
of that model. Keep concurrency, suspension, cancellation and foreign
calls open until their execution rules exist.
