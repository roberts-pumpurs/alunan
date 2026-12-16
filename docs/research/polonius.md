# How much of Alunan's borrow checker can Polonius provide?

Can grep clear `pending` before calling `report`?

```sh
rg -n 'let line|pending\.bytes|report\(line|pending\.clear|Buffer\.free' examples/grep.alu
```

Follow both branches that produce `line`. On a split line, `report`
still reads `pending`. A clear before the call could invalidate that
view. After the call, the view has no further use. Follow the `?`
separately to see how the error path releases the owner.

[ADR 0060](../adr/0060-loan-analysis.md) keeps `polonius-engine` as a
reference in tests. The compiler supplies the same typed graph to
[the translator](../../src/adr_0060_loan_analysis/reference.rs)
and Alunan's loan checker.

## Two implementations share the name

The [published crate](https://docs.rs/polonius-engine/0.13.0/polonius_engine/)
accepts tables of facts. It derives new facts by applying rules until
the answer stops changing. Rust calls the corresponding fact generator
[legacy](https://doc.rust-lang.org/nightly/nightly-rustc/rustc_borrowck/polonius/legacy/index.html).

The [Rust team's design update](https://blog.rust-lang.org/inside-rust/2023/10/06/polonius-update/)
explains the move away from that implementation. The [in-tree analysis](https://doc.rust-lang.org/nightly/nightly-rustc/rustc_borrowck/polonius/index.html)
follows paths in a graph that combines lifetime constraints and
control flow. The [August 2026 announcement](https://blog.rust-lang.org/2026/08/04/enabling-polonius-alpha-on-nightly/)
describes the performance problems with the original formulation
and the scope of Polonius Alpha. Timing the crate tells us nothing
directly about the speed of the nightly implementation.

The [Rust source experiment](conditional-borrows.md) ran ten programs
in four configurations. On Rust 1.96.1 and nightly 2026-11-25 with
`-Zpolonius=off`, returning a borrowed map entry on a hit prevented
insertion on a miss. Both `legacy` and `next` accepted the program.
The hit returns before the mutation. All four rejected the repeated
condition below.

## What the library needs from us

A **loan** identifies a borrow. An **origin** records which loans a
reference might carry at a given point. A **point** marks a position
in the function, fine enough to distinguish a read and a write in
the same block. See [Matsakis on origins](https://smallcultfollowing.com/babysteps/blog/2023/09/22/polonius-part-1/)
and the [loan rules](https://rust-lang.github.io/polonius/rules/loans.html).

For a simplified failing path, Alunan would supply these
[inputs](https://docs.rs/polonius-engine/0.13.0/polonius_engine/struct.AllFacts.html).

```text
0   line = pending.bytes()
1   pending.clear()
2   report(line, pattern)

cfg_edge                   (0, 1), (1, 2)
loan_issued_at             (view, pendingLoan, 0)
var_defined_at             (line, 0)
use_of_var_derefs_origin   (line, view)
loan_invalidated_at        (1, pendingLoan)
var_used_at                (line, 2)
```

The use at 2 keeps the view live at 1. The loan from 0 reaches 1.
The compiler tells the engine that the clear conflicts with this
loan. The engine reports the pair of point 1 and `pendingLoan`.
Swapping the last two operations lets the loan end before the clear.

The Rust API takes `(point, loan)` for invalidation. The book shows
`(loan, point)` in its rules. The [implementation reverses the pair](https://github.com/rust-lang/polonius/blob/741e6095fe50f468982d4d253e842eb7d12ed9d3/polonius-engine/src/output/mod.rs#L229-L238)
internally. The probe uses distinct Rust types for these IDs.

## What we tested directly

The [probe](polonius/loans.rs) runs 17 scenarios with hand-built facts
through three [algorithms](https://docs.rs/polonius-engine/latest/polonius_engine/enum.Algorithm.html).
`Naive`, `DatafrogOpt` and `Hybrid` agreed on all 17. These examples
check the engine and its interface. They cannot establish that an
Alunan compiler generates complete facts.

| Case | Engine result | What Alunan must supply |
| --- | --- | --- |
| Clear before or after last use | Reject before, allow after | Identify operations that could invalidate the view. |
| A loop reads the same view again | Reject the clear. Allow it if the next iteration replaces the view first. | Include the back edge and the new definition. |
| Read a derived slice after clearing its parent | Reject with the origin dependency. Omit that one fact and the error disappears. | Carry the dependency through slicing and calls. |
| Borrow `0..4`, then write `4..8` or `3..8` | Allow the first, reject the second, given our overlap calculation. | Compute the conflicting ranges before submitting invalidations. |
| Borrow `2..2` inside a write range | Allow the byte write. Reject reallocation when supplied as an invalidation. | Distinguish access to bytes from loss of storage. |
| Move the buffer and use it again | Report a move error. | Name the moved path and the later use. |
| A failed call skips the only release | No error. | Track [outstanding owners](../adr/0014-explicit-cleanup.md) on every exit. |

The [engine source](https://github.com/rust-lang/polonius/blob/741e6095fe50f468982d4d253e842eb7d12ed9d3/polonius-engine/src/output/mod.rs#L179-L195)
warns that move errors can make subsequent loan results unreliable.
Report the move failure first. Keep the borrow site, conflicting access
and later use in Alunan's [source tables](../adr/0059-compiler-data.md)
so a diagnostic can explain all three.

## Why a repeated condition matters

```text
let line = if takeLeft { left.bytes() } else { right.bytes() }
if takeLeft {
    right.clear()
}
report(line, pattern)
```

The ordinary graph has a path from the right borrow through the join
to the clear. Taking that path requires the same immutable Boolean to
be false and then true. Replacing the second test with an independent
Boolean makes the path possible. Both programs supply the same edges
and loan facts. The engine reports a conflict in both.

Keeping the two arms separate through the clear removed the false
alarm. Clearing `left` on that arm still produced an error. This
experiment gives the engine extra information by changing the edges.
Only the [same binding](../adr/0053-conditional-borrows.md) justified
that change. Cloning paths for every condition can multiply the graph.

Instead, keep the original graph and record which condition selected
each candidate loan. First find possible conflicts. Then ask whether
the selection and the access can occur together. For `right.clear()`,
the question is whether `!takeLeft && takeLeft` can hold. For a write
through a slice, include [overlap in the original storage](../adr/0055-disjoint-borrows.md).
Exclude a conflict only with a proof covering every way the loan
could reach that access. Forget a condition when its value can change
across a loop. A failed proof leaves the conflict in place.

## Cost of a single view

```sh
python3 docs/research/conditional_borrows.py
cd docs/research/polonius
cargo test --locked
cargo test --locked --release -- --ignored --nocapture
```

The Python comparison needs the pinned nightly. The engine tests use
stable Rust. On an Apple M4 Pro with Rust 1.96.1 and
`polonius-engine` 0.13.0, I timed one view across a straight sequence
of edges. The access occurs one point after the last use or one point
before it. Values are median microseconds for 31 calls to
[`Output::compute`](https://docs.rs/polonius-engine/latest/polonius_engine/struct.Output.html)
after one warmup, with debug output disabled.

| Edges | DatafrogOpt, safe | Hybrid, safe | DatafrogOpt, conflict | Hybrid, conflict |
| ---: | ---: | ---: | ---: | ---: |
| 16 | 31.9 | 10.5 | 31.2 | 32.3 |
| 128 | 169.8 | 43.5 | 144.2 | 140.0 |
| 1,024 | 965.5 | 210.9 | 795.9 | 719.8 |

Hybrid runs a cheaper first check that can finish early. It helped
most on the safe examples. The measurement excludes fact generation,
diagnostics and arithmetic proofs. It says little about many loans
at a join.

## The compiler's grep graph

Run these commands at the repository root.

```sh
cargo test --locked polonius_
cargo test --locked --release polonius_cost -- --ignored --nocapture
```

Naive, Hybrid and DatafrogOpt agreed with Alunan on the borrow and
conflicting access across 26 function graphs. The six programs cover
grep, an early clear, a derived view with both orders of the clear and
two loops. One loop reads an invalidated view on the next iteration.
The other takes a fresh view each time. Removing just the dependency
for `&line[0..line.len()]` hid the early clear from Hybrid. Keep the
source expectations independent of both checkers.

On the same M4 Pro, each timing includes the work after lowering through
rendering any error. The engine times include translation. Alunan also
labels the later use. The table gives median microseconds over 61 rounds
after one warmup, rotating the order. The edits measure only `search`.
They exclude parsing, disk access, arithmetic checks and cache lookup.

| Input | Points | Loans | Alunan | Hybrid | DatafrogOpt |
| --- | ---: | ---: | ---: | ---: | ---: |
| All six grep functions | 210 | 6 | 662.25 | 60.63 | 92.08 |
| Derived view | 96 | 6 | 844.08 | 19.08 | 34.83 |
| Clear before derived use | 97 | 6 | 25.63 | 40.71 | 39.17 |

Alunan stops at the first error. On both valid programs it repeatedly
copies loans, conditions and conflicts around the loop after the last
use. Measure the effect of dropping those loans before choosing an
engine. The translation covers byte views and whole writes. It cannot
decide whether two guarded writes overlap.

## Stop carrying loans after their last possible use

The [backward pass](../../src/adr_0060_loan_analysis.rs) starts with
the views each successor needs. It removes each definition and adds
its inputs, including named field references that lowering rewrote
to the original slot. It repeats until the sets stop changing. The
forward pass then drops loans for views absent at the next block.
It keeps every field of a live record.

Run `cargo test --locked live_views -- --nocapture` to compare exact
diagnostics with pruning on and off. The first run covered 562 function
graphs in the examples and test programs that passed lowering. The
release command above times both versions in the same process.

| Input | Pruned, µs | Unpruned, µs | Hybrid, µs | DatafrogOpt, µs |
| --- | ---: | ---: | ---: | ---: |
| All six grep functions | 45.50 | 691.71 | 55.92 | 81.17 |
| Derived view | 23.50 | 874.25 | 17.29 | 31.58 |
| Clear before derived use | 21.63 | 25.75 | 37.04 | 35.58 |

Keep Alunan's checker in production. Hybrid saved about 6 µs on the
valid edit. It took longer on the other two inputs and still needs
Alunan's path conditions, byte ranges and last-use diagnostics.
Keep Polonius as a test dependency. These timings cover loan analysis
alone. They do not predict the speedup of a full compiler invocation.

## Naming a view after a clear

A seventh program in `polonius_matches` reads `buffer.bytes()`, calls
`buffer.clear()` and then binds an unused name to the old view. The
binding needs no copy at runtime. Both checkers still need the read
during loan analysis. Hybrid, DatafrogOpt, Naive and Alunan all report
the clear and the original borrow. Run `cargo test --locked polonius_matches`.

On the unchanged pilot, compare `alunan dump-ir examples/grep.alu`
and `alunan dump-c examples/grep.alu` against `6a90b7b`. The number
of `Bytes = copy` instructions fell from four to two. The generated
C shrank from 16,698 to 16,616 bytes. These counts measure compiler
output before Clang optimizes the program.
