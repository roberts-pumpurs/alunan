# Can different comparisons prove that a borrow is safe?

Yes for the two comparisons below. [ADR 0053](../adr/0053-conditional-borrows.md)
accepts a repeated immutable Boolean, option B. This experiment tests
option C, where the compiler has to relate different conditions.
[ADR 0054](../adr/0054-borrow-conditions.md) accepts this restricted form of C.

```text
let line = if index < mid { left.bytes() } else { right.bytes() }
if mid <= index {
    left.clear()
}
inspect(line)
```

Search for `left.bytes()` and `left.clear()`. Read the conditions
above both calls and check for writes to `index` and `mid` between
them. Assume that the two buffers have distinct storage. The clear
can invalidate `line` only if both conditions can hold at once.

| Choice of `left` | Condition for clearing `left` | Result |
| --- | --- | --- |
| `index < mid` | `mid <= index` | Safe. At equality the view comes from `right`. |
| `index <= mid` | `mid <= index` | Conflict at `index = mid = 0`. |
| `index < mid` | `mid <= lower && lower <= index` | Safe. The two comparisons imply `mid <= index`. |
| `index < mid` | `lower <= index` | Conflict at `lower = index = 0`, `mid = 1`. |

The third row shows what C adds beyond recognizing an opposite
comparison. It can reuse facts about a third value. Under B, a
programmer can save the decision in `let takeLeft = index < mid`
and guard the clear with `if !takeLeft` in the first example. That
rewrite would change which paths clear the buffer in the third row.

## Why assignment matters

Insert `index = next` before the second test. The original safe pair
now admits a conflict. With `index = 0` and `mid = 1`, the first test
borrows `left`. With `next = 1`, the second test clears it. The model
keeps the first comparison about the old value and uses the new value
in the second. Saving the original Boolean also works after assignment
if the program intends to act on the earlier choice.

A compiler that treats both tests as statements about the latest
`index` could accept a use after invalidation. The same issue arises
when a helper mutates a buffer through a reference. A fact about the
old length cannot justify a write based on the new length.

## What the experiment checks

```sh
uv run --script docs/research/refinement_borrows.py --bench
```

The [probe](refinement_borrows.py) parses a fixed fragment with the
[pilot grammar](complexity/pilot.lark). It assumes one live shared
view, two distinct buffers and a later read. It reuses the
[indexing experiment's](indexing.py) comparison operators and Z3
dependency. The inputs are independent Booleans and integers in the
unsigned 64-bit range. The only assignment replaces `index` with
`next`. There is no arithmetic that can overflow.

Four cases use Boolean identity without a solver query. Of the
remaining eight, Z3 proves two conflicts impossible and supplies
inputs for six conflicts. A thirteenth case repeats a safe comparison
with the solver's resource limit set to one. The solver returns
`unknown`. Only a proof that the conflict is impossible permits the
write. An inconclusive check should identify the missing relationship
and suggest a rewrite under B.

On an Apple M4 Pro with Z3 5.5.0, median times over 11 batches were
0.22 ms for one query, 3.34 ms for 100 and 31.37 ms for 1,000. Each
batch uses a fresh solver and [incremental checks](https://theory.stanford.edu/~nikolaj/programmingz3.html).
Each site has its own midpoint. The benchmark alternates the two safe
numeric examples. It times solver calls and Python result handling.
It excludes parsing, building formulas and discovering live borrows.
These small queries cannot predict whole-program compilation time.

## Where the compiler can trust a fact

[Flux](https://arxiv.org/pdf/2207.04034#page=2) uses Rust's ownership
guarantees to reason about refinements. [ConSORT](https://arxiv.org/pdf/2002.07770)
combines permissions with refinements to reason about aliasing and
mutation. Its [extension for nested arrays, section 4](https://drops.dagstuhl.de/storage/00lipics/lipics-vol372-ecoop2026/html/LIPIcs.ECOOP.2026.6/LIPIcs.ECOOP.2026.6.html)
infers ownership before refinements. These systems illustrate a
dependency that matters for C. Alunan cannot assume a write is safe
to establish a fact and then use that fact to authorize the same write.

Use the following checks in the first Rust implementation.

1. Find live borrows and overlapping accesses with the ordinary
   checker. Apply B first. For [grep](../../examples/grep.alu),
   `pending.clear()` follows the last use, so it needs no query.
2. For a remaining conflict, ask whether the choice of source and
   the proposed access can coincide under facts established before
   the access. Start with immutable Boolean and `usize` inputs,
   comparisons and conjunctions. Keep the conditions on each borrow
   instead of enumerating complete paths.
3. Accept the access only if every possible conflict is excluded.
   Keep the [existing work limit](../adr/0034-general-refinements.md)
   and distinguish a concrete counterexample from an incomplete proof.
   Add no runtime check or programmer proof.
4. Keep both sources when a function only promises `from { a, b }`.
   Neither the function name nor a Boolean argument tells the caller
   which source the function actually selects.

The experiment does not establish safety for borrowed mutable state,
loops carrying views across iterations, reborrowing through calls or
overlapping slices of one allocation. The [disjoint borrow
experiment](disjoint-borrows.md) tests the last case separately.
Measure extra queries and edit times in the pilot and a second program.

## Compiler measurements

The [loan checker](../../src/adr_0060_loan_analysis.rs) records the guards
that hold at a possible invalidation. It asks [Z3](../../src/adr_0054_borrow_conditions.rs)
about those comparisons only when a read still needs the bytes. A later
comparison cannot establish a numeric fact for an earlier write.
Queries share the function's five seconds with arithmetic checks.

Run these commands from the repository root.

```sh
cargo build --locked --release
python3 docs/research/pilot/guards.py
target/release/alunan check tests/programs/guarded-view.alu --trace
target/release/alunan check tests/programs/overlapping-guards.alu
cargo test --locked adr_0054_borrow_conditions
cargo test --locked guarded_view
```

[The script](pilot/guards.py) launches a compiler process per check.
Each of seven sequences starts with a new cache directory on the M4 Pro.
The table reports median wall time including startup. The edit changes
grep to prefix matching or replaces the transitive comparison with
`mid <= index`. Counts cover numeric borrow queries only.

| Program | Empty cache, ms | Unchanged, ms | Edited, ms | Queries per invocation |
| --- | ---: | ---: | ---: | ---: |
| [grep](../../examples/grep.alu) | 410.74 | 6.05 | 71.95 | 0 |
| [Derived view](../../tests/programs/guarded-view.alu) | 45.72 | 9.02 | 41.76 | 1 |

Keep the graph check first. Grep resolves its loans without a solver
query. A repeated check of the smaller program still makes one query
because the cache stores only arithmetic proofs. The native test counts
three conditional branches in the emitted C, one for each source test.

## Snapshots outside the entry block

At `4bb8091`, an early return before `let index = args.len();` made
the [guarded snapshot](../../tests/programs/guarded-snapshot.alu) fail.
The checker treated the same saved count as two unrelated numbers.
The new checker derives a graph from the block exits. It uses
`petgraph::algo::kosaraju_scc` to find cycles, including self-loops.
Every block outside a cycle runs at most once per invocation. A
single definition there keeps its identity. The same applies to the
success value of `?`. Reassignment still invalidates the slot.

Run `cargo build --locked --release` and `python3 docs/research/pilot/guards.py`.
The snapshot took 37.62 ms with an empty cache, 5.75 ms unchanged and
38.59 ms after reversing the comparison to `index >= mid`. Each made
one borrow query. Grep made zero. In the same run its medians were
632.38 ms, 4.87 ms and 56.88 ms. These timings include arithmetic
proofs and process startup. They do not isolate graph construction.
The release binary grew from 28,047,248 to 28,331,792 bytes on this
Mac. The existing parser build already used petgraph. Linking it into
the compiler gives an iterative cycle check without keeping an extra
graph in the checked program.

A diagnostic can show inputs that satisfy the displayed comparisons.
Other conditions may still prevent execution from reaching that code.

## Reusing numeric borrow proofs

Build `738cd10` in a separate checkout and pass its release binary to
the [same script](pilot/guards.py) as the current compiler. Run each
command from the current checkout.

```sh
cargo build --locked --release
python3 docs/research/pilot/guards.py /path/to/738cd10/target/release/alunan
python3 docs/research/pilot/guards.py
cargo test --locked -- disk_cache_reuses_only disk_cache_distinguishes_derived guarded_snapshot
```

Each entry gives the median milliseconds for seven standalone checks
on the same M4 Pro, first at `738cd10`, then with reuse. Each sequence
starts with a fresh home directory. The script counts Z3 calls in the
trace separately from cache hits.

| Program | Empty cache | Unchanged | Edit | Borrow queries after edit |
| --- | ---: | ---: | ---: | ---: |
| Guarded snapshot | 39.52 / 38.75 | 6.28 / 4.12 | 40.34 / 39.64 | 1 / 1 |
| Adjacent writes | 101.92 / 102.26 | 9.31 / 4.54 | 101.67 / 97.28 | 9 / 0 |
| Grep | 646.78 / 645.53 | 5.11 / 5.05 | 58.52 / 58.04 | 0 / 0 |
| Derived view | 43.10 / 42.15 | 7.41 / 4.28 | 39.05 / 38.17 | 1 / 1 |

Keep the successful numeric proofs. All four unchanged checks now
make zero borrow queries. Grep already needed none. Editing the byte
written in [adjacent-write.alu](../../tests/programs/adjacent-write.alu)
preserves every range and guard. Arithmetic still rechecks the edited
body, which accounts for most of the time. Reversing a comparison or
shortening the chain of comparisons causes a fresh borrow query.

The loan pass still finds conflicts on each revision. For each numeric
query the key includes stable inputs, their defining arithmetic, guard
polarity, the original slice offsets and the proposed access. The same
definitions feed Z3. Changing only [addition](../../tests/programs/adjacent-derived.alu)
to [subtraction](../../tests/programs/adjacent-derived-wrong.alu)
now invalidates the proof. At `i = 1` the new offset is zero and
the borrowed prefix still covers that byte.
