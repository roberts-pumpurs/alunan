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
| [Two arenas and a swap](../tests/programs/arena-swap.alu) | 2 | 8 | 4 command runs |
| [Growth across a join](../tests/programs/arena-join.alu) | 4 | 12 | 8 command runs |
| [Two growth attempts](../tests/programs/repeated-growth.alu) | 2 | 4 | 8 command runs |
| [Two files in one grant](../tests/programs/grant-transfer.alu) | 1 | 9 | 19 command runs |
| [Nested catches and cleanup](../tests/support/exit_scopes.rs) | 2 | 6 | 8 command runs |

The tests predict the verdict from the source choices before the
compiler builds its graph. Both engines matched the expected output
for every legal case. The [finite model](#two-blocks-and-two-bindings)
checks the compiler's verdict and graph for 154 straight-line functions
and 74 functions with a branch. Another 54 functions take two views
of one block, and 200 start with two blocks. The
[operation inventory](ownership-operations.md) traces each graph operation
and exit through the compiler. Only the fragment below has a proof of
preservation.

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
- [x] Check [allocator identity](adr/0027-allocator-identity.md) and
  [resource effects](adr/0028-resource-effects.md) with
  [two arenas](../tests/programs/arena-swap.alu). Two one-byte buffers
  leave room for a two-byte replacement in a four-byte pool. With
  three bytes the replacement fails. Try both paths with and without
  a swap. The [interpreter](../src/adr_0004_allocation.rs) and
  [native host](../tests/native_arena.c) track live blocks per arena
  in tests. Reset must find no live blocks in that pool. The view of
  `marker` in the other pool must still read `K`. Returning a view of
  either local buffer through `view` or `through` must fail.
- [x] Follow [file owners](adr/0029-scoped-io.md) through a
  [grant](adr/0031-grant-identity.md). In
  [the transfer program](../tests/programs/grant-transfer.alu),
  `deliver` splits a pair and sends the second file first. The
  [host trace](../tests/support/grants.rs) must read `12BbAa` after
  two opens. Capitals mark appends and lowercase letters mark closes.
  Try all 16 combinations of append and close failures, plus three
  paths where an open fails. Reject a second close in every arm of
  `finish` and a pair returned outside the grant.
- [x] Run the same 19 cases with [independent grants](../tests/programs/record-grants.alu)
  for identical paths. `cargo test --locked --bin alunan --test native_grep --test packages -- record_grants grant_identity`
  checks both traces. Swapping the two arguments of `pack` must fail
  at the annotated result even though both policies are `Logs`.
- [x] Check a [handler capture](adr/0063-stateful-handlers.md) across
  callbacks and nested [panic](adr/0048-panic-recovery.md) and
  [raise](adr/0049-typed-raise.md) catches. In
  [the program](../tests/programs/handler-cleanup.alu), `Record`
  writes `X` before the validator runs. The catches protect a read-only
  call. The two `?` operators propagate errors out of the attempt.
  On either error and on success, the host observes the inner release,
  the writes of `oo` and `X`, then the outer release. This checks the
  order at recovery. A protected call cannot take a mutable allocator
  argument or mutate a handler capture.
- [x] Compare [permanent handoff](adr/0046-never.md) and
  [abort](adr/0047-abort.md). Adding a conditional `Never` call inside
  the attempt strands scheduled releases and must fail.
  Direct process abort skips both releases and the native exit hook.
  Run `cargo test --locked handoff` for the legal release and transfer
  paths for buffers and files.

### 4. Audit coverage and check a formal model

Mark a rule verified only for a stated set of programs. Record the
source operation, the expected verdict and the observable result for
each legal path. Keep [memory safety](adr/0011-memory-safety.md)
open wherever the model still excludes an operation.

- [x] Trace each [operation and exit](ownership-operations.md) from
  lowering through checks and erasure to both engines.
  `cargo test --locked ownership_model_inventory` checks source
  sites in the [source cases](../src/adr_0036_compiler_architecture/inventory.rs).
  Loading imports covers the success read in
  [recovery-value](../tests/programs/recovery-value.alu). The
  [branch example](../tests/programs/branch-owner.alu) covers a legal
  escape check alongside the rejected edit below.
- [x] Break and restore a valid source for each ownership family.
  Run `cargo test --locked --test incremental ownership_model`.
  The [test](../tests/incremental.rs) compares diagnostics including
  source locations across `check`, `run` and `build`. Each command
  gets its own empty cache for comparison with the cache retained
  across edits. On arm64 macOS it executes both builds before the
  edit and after restoration. A rejection must leave no executable.
- [x] Start the [formal proof experiment](../IDEAS.md#formal-proofs)
  with the finite model below. Check preservation and exhibit a
  counterexample when release ignores a live view.
- [x] Extend the comparison to a branch that moves the owner on
  just one path. Check which binding the program can use at the join.

#### Two blocks and two bindings

Run `cargo test --locked ownership_model`. The
[model](../src/adr_0014_explicit_cleanup/model.rs) starts with one or
two logical blocks. At entry, `a` owns the first and `b` owns the second
if present. Each block has a live bit and a version bit. Each binding
holds a block number or nothing. Two slots record shared views. A final
bit marks return.

Exactly one binding must own a live allocation. Neither binding may
own a dead one. A view needs its original owner, block and version. Return requires all
storage released. The test checks the initial state and every permitted
step out of each state satisfying those conditions. This proves them
by induction for the model. Remove the live-view check on release and
two steps suffice to break it. Borrow `a`, then free `a`.

| Source | Typed graph | Condition |
| --- | --- | --- |
| `let v = a.bytes()` | `BufferView` | The binding owns the block. Record the owner and current version in the selected slot. |
| `discard v.len()` | `Len` | This is the view's only read in the generated functions. |
| `appendGrowing(&mut a, b"+", left)` | `Append` | Growth needs exclusive access even if the request fails. Success toggles the version. Failure preserves the block. |
| `let b = move a` | `MoveBuffer` | The source owns the block and its view has ended. |
| `Buffer.free(move b, alloc)` | `Free` | The binding owns the block and has no live view. |
| End of the function | `Return(None)` | No binding owns the block. |

Why does a move invalidate a view even when no bytes change? Search
for `Op::BufferView` and `Op::MoveBuffer` in the
[interpreter](../src/adr_0036_compiler_architecture/interpret.rs)
and the [native backend](../src/adr_0039_native_backend/mod.rs).
The interpreter's view refers to the source slot, which the move
empties. Native code keeps a pointer and a length. The
[loan check](../src/adr_0060_loan_analysis.rs) rejects the move
before either engine can observe that difference.

The generator allows at most one move, one view with one read and
two releases. It compares all 154 statement orders that respect
declaration order with the graph before ownership checks. The compiler
rejects 149 and preserves the same operations after erasure for the
five legal functions.

#### Can the first read end both loans?

Search for `ownership_model_two_views` in the [model](../src/adr_0014_explicit_cleanup/model.rs).
Each view slot is empty or records the binding, block and version
of the bytes it saw. Clearing a buffer toggles the version. One bit
suffices because the first invalid change already breaks preservation.
Four bit pairs for liveness, four for versions, nine pairs of bindings,
nine choices per view and two return states give 23,328 candidates.
Check all 15 operations from every valid state. A check of only the first
slot would allow a clear, growth, move or free while the second view
still needs the original bytes.

Start both views on `a` or move to `b` first. Read the views in either
order or finish the first read before taking the second view. Try a
clear at every position. After both declarations, also try a release
or a move to the remaining binding. The compiler rejected 31 programs
and accepted 23. The test compares each source with the lowered graph
and repeats the comparison after erasure for accepted programs.

#### Can a loan block a write to the other allocation?

Search for `ownership_model_swaps`. Take two views of the same block
or one view of each. Read them in either order. Insert a swap, a clear
or a release before, between or after these four operations. A swap
needs both bindings free of loans. Clearing or releasing one block
leaves views of the other intact. Of 200 functions, 104 passed and 96
failed. These probes compare graph operations. The
[arena example](../tests/programs/arena-swap.alu) checks the bytes after
a swap and growth.

The [swap loop](../tests/programs/swap-loop.alu) takes fresh views of
both blocks on each iteration. For zero through three iterations, the
interpreter must print the blocks in the order predicted by the model.
The [native harness](../tests/native_grep.rs) also checks each address
at release. Deferred cleanup frees block 2 first after an even number
of swaps and block 1 first after an odd number. Moving either read
after the swap must fail at compile time.

#### What survives a failed replacement at a join?

Run `cargo test --locked ownership_model_growth`. In
[arena-join](../tests/programs/arena-join.alu), `grow` saves a view
of one buffer and tries to append `+` to the other. It prints the target
inside the branch and reads the saved view after the join.
Follow `v` and `w` into `saved`. The model checks both paths before
and after erasure, including the allocator identity on each append
and release.

#### When can growth release the original allocation?

Search for `Storage` in the [physical model](../tests/support/arena_join.rs).
At entry to `grow`, requests 1 and 2 hold `a` and `b` in separate arenas.
Each owner names its current request. A separate table records the
allocator of every live request. Request 3 needs two bytes. It fits in
the three-byte arena. In the two-byte arena it fails, leaving the
owners, live requests and bytes unchanged.

On success both owners still hold their original requests during
the copy. Only the append can use request 3. Before the old request
can be released, request 3 must hold the original byte. The model
then transfers the owner to request 3, releases the old request
and appends `+`. Compare [Buffer::append](../src/adr_0004_allocation.rs)
and [append in C](../src/adr_0039_native_backend/runtime.c). The model
groups the pointer change and release into one step. The two engines
perform them in opposite orders.

For each target, arena size assignment and declaration order of the
two defers, the model tries nine actions at every reachable state.
It can request storage in either pool, copy, or release any of three
requests in either pool. Exactly one action must succeed until no
storage remains. The test checks the live table after each step.
For example, dropping request 1 before copying `a` leaves its owner
without storage. Allowing either defer to run first gives two legal
successors where the source requires one.

The [logical model](../src/adr_0014_explicit_cleanup/model.rs) checks
the release sequence against the version of each block at growth and
cleanup. Both engines print the bytes predicted by the physical model.
The [native test host](../tests/native_arena.c) checks both original
pointers at request 3, the allocator on each release and the copied
byte when the old request is released. It clears released bytes since
arena storage stays readable until reset.

| Target | Result | Lines printed | Release order in the fixture | With defers reversed |
| --- | --- | --- | --- | --- |
| `a` | Failure | `a`, `b` | 2, 1 | 1, 2 |
| `a` | Success | `a+`, `b` | 1, 2, 3 | 1, 3, 2 |
| `b` | Failure | `b`, `a` | 2, 1 | 1, 2 |
| `b` | Success | `b+`, `a` | 2, 3, 1 | 2, 1, 3 |

Two edits save a view of the target. Two more omit a deferred
release. The logical model and compiler reject all four edits.
Four edits pass the other allocator to the append or release.
The compiler rejects those during lowering, before graph comparison.
Four more edits try to read or grow either buffer after `main`
moves both into `grow`. Each must identify the use of the moved buffer.

#### Can a new request reuse the first address?

Run `cargo test --locked ownership_model_growth`. In
[repeated-growth](../tests/programs/repeated-growth.alu), `grow` saves
a view of `b`, then tries to append `+` and `!` to `a`. Both buffers
use the same allocator. Requests 1 and 2 each hold one byte. Request 3
asks for two bytes. Request 4 asks for four bytes if request 3 succeeded
and two if it failed. The second line must always print `b`.

| Request 3 | Request 4 | First line | Release order in the fixture | With defers reversed |
| --- | --- | --- | --- | --- |
| Success | Success | `a+!` | 1, 3, 2, 4 | 1, 3, 4, 2 |
| Success | Failure | `a+` | 1, 2, 3 | 1, 3, 2 |
| Failure | Success | `a!` | 1, 2, 4 | 1, 4, 2 |
| Failure | Failure | `a` | 2, 1 | 1, 2 |

Search for `Storage` and `owed` in the [physical model](../tests/support/arena_join.rs).
Three slots hold up to three live requests. At each step the model
tries 11 actions. It can allocate in either pool, copy or release any
of four requests in either pool. Both owners use pool 0, so the model
must reject every action on pool 1. Each successful request requires
one release. A failed attempt leaves both owners, all slots and their
bytes intact. If only request 4 fails, `a` still owns request 3.

The [interpreter test](../src/adr_0014_explicit_cleanup/model.rs) maps
live pointers to slots. The [native test allocator](../tests/native_growth.c)
returns the address of the first free slot and checks the copied bytes
before releasing the old block. Both tests compare request sizes,
outcomes, slots and release order with the model. Swap the final two
releases in the generated C for the original fixture and let both
requests succeed. The program still prints the same bytes and exits
with zero. The test fails because the trace shows request 4 before
request 2.

After two successes, request 4 occupies slot 0 at the original address
of request 1 in native code. A pointer alone cannot distinguish the
two lifetimes. The model rejects a read through request 1 even though
slot 0 holds readable bytes again. For each cleanup order, change
`saved` to borrow `a` just before either append. The compiler must
identify that borrow, the conflicting append and `Stdout.line(saved)`.

#### What happens after any number of growth attempts?

Run `python3 -Bu tests/buffer_history.py` with Lean 4.36.0. The
[history proof](../verification/BufferHistory.lean) covers any finite
sequence of grows and clears on one local buffer. The second buffer
keeps its bytes, capacity and request. Clear keeps the allocation.
A refused request or a length overflow leaves the owner intact.
A successful replacement preserves the prefix and takes a fresh
request number. The machine records no physical address.

For each request, count releases in both growth and cleanup events
and add the number of live owners. The sum stays one for a successful
request and zero otherwise. After both frees in either order, only
the releases remain. [ADR 0289](adr/0289-buffer-histories.md) gives
the machine and slot assumptions.

#### Which owner reaches the join?

Run `cargo test --locked ownership_model_joins`. Each arm can keep
`a`, move it to `b`, free `a`, move and free `b`, or move and free
`b` and return. Excluding two returning arms leaves 24 pairs.
After the branch, try doing nothing, freeing `a`, or reading it
before freeing it. Two more functions move `a` into a common
result `b` on both arms and then try each binding. Only `b` works.

The model follows both paths and requires each to be legal. A
returning arm never reaches the later read. The compiler rejects
59 of the 74 functions. For the other 15 the test compares both
paths again after erasure, counting the two moves through a temporary
into the common result as one transfer.

In [branch-owner](../tests/programs/branch-owner.alu), removing
`return ()` leaves one path without an owner at the join. Returning
`&part[0..1]` instead of `a.bytes()` lets a view escape its array.
Both edits must fail. With the original program, both engines release
the five-byte block once. With no arguments they print `xx` then
`saved`. One argument selects `short`. Two arguments select the
early return and print `saved`.

#### Do cached proofs change a verdict?

The incremental test rejects 14 edits. It runs each original and
restored program with arguments `x y` and compares the output and
exit status. The last column gives the observed result for that input.

| Source in [tests/programs](../tests/programs) | Rejected edit | Original and restored |
| --- | --- | --- |
| `branch-owner.alu` | Read `a` after moving it to `b`, omit the early return or let `part` escape | Prints `saved` |
| `selected-storage.alu` | Clear the selected field before reading it | Prints `left` |
| `selected-storage-loop.alu` | Move the result before the last read | Prints `left` then `right` |
| [Inline loop](../tests/incremental.rs) | Reuse the view after clearing the buffer | Exits with 0 |
| `adjacent-write.alu` | Write inside the saved slice | Final lines of the two calls are `..XZY` and `!.XZY` |
| `buffer-pair.alu` | Omit the deferred release of `right` | Prints `left` then `right` |
| `finish-split.alu` | Drop the cleanup payload | Prints `ready`, `22` and `1`, exits with 2 |
| `recovery-value.alu` | Inspect an already moved result | Exits with 0 |
| `arena-swap.alu` | Return a view of the scratch buffer | Prints `K` after the reset |
| `grant-transfer.alu` | Close a transferred file again | Exits with 1 when opening fails |
| `handler-cleanup.alu` | Read an exclusively captured array | Prints `oo` then `X` |
| `handoff.alu` | Leave another owner live at a permanent call | Aborts with 134 |

The compiler reuses arithmetic and numeric borrow proofs. It caches
[`comptime` results](adr/0003-compile-time-evaluation.md) separately. The test
checks for both cache hits in [adjacent-write](../tests/programs/adjacent-write.alu).
For a separate comparison across the whole [program corpus](research/pilot/corpus.py),
run `cargo build --locked --release` then
`python3 docs/research/pilot/corpus.py` on arm64 macOS.

The finite model covers at most two logical blocks, two owner
bindings and two shared views. The logical model treats successful
growth as one version change. The physical model starts with two live
one-byte buffers. It checks one replacement attempt in separate arenas
or two attempts on the same owner with one shared allocator. The shared
allocator reuses one address after two successes. Longer physical
sequences, growth of both owners and other reuse policies remain open.
The Lean history proof counts logical requests. It does not model
addresses or establish source-to-graph correspondence for arbitrary
programs.
Concurrency, suspension, cancellation and foreign calls need their
own execution rules.
