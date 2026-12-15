# Which borrowing questions need a solver?

Can `pending.clear()` invalidate a future read? Can the offset in
`line[start + i]` overflow? Start with the [grep pilot](../../examples/grep.alu).

```sh
rg -n 'pending\.bytes|report\(line|pending\.clear|start <=|i < pattern|start \+ i' examples/grep.alu
```

Follow `line` through the call and around the loop. The next iteration
defines a fresh view before reading it. For the offset, follow the early
return and both loop guards. One question concerns the next use of a
value. The other requires a relationship among four integers.

[ADR 0060](../adr/0060-loan-analysis.md) accepts the loan model.
I recommend starting with graph traversal and immutable Boolean
identity, then asking Z3 about unresolved arithmetic. Keep this
choice experimental until we have timings on the compiler's own graph.

## What other systems solve

| System | Where the constraints go | Lesson for Alunan |
| --- | --- | --- |
| [Rust region inference](https://rustc-dev-guide.rust-lang.org/borrow-check/region-inference.html) and [Polonius](https://doc.rust-lang.org/nightly/nightly-rustc/rustc_borrowck/polonius/index.html) | Rust propagates lifetime requirements. Polonius tracks which loans can reach a point through control flow and lifetime relationships. | A graph algorithm can solve a system of constraints directly. |
| [Ferrara and Müller](https://pmpub.inf.ethz.ch/publications/FerraraMueller12.pdf) | Their analysis approximates permission requirements at heap locations and solves the resulting constraints with linear programming. | Inferring permissions is possible. Alunan already declares many permissions, which reduces what we have to infer. |
| [ConSORT for nested arrays, section 4](https://drops.dagstuhl.de/storage/00lipics/lipics-vol372-ecoop2026/html/LIPIcs.ECOOP.2026.6/LIPIcs.ECOOP.2026.6.html) | The implementation infers ordinary types first. It solves ownership templates with an SMT solver before generating logical rules for refinements. | Separate the assumptions each proof can use. |
| [Flux](https://arxiv.org/abs/2207.04034) | The refinement checker exploits aliasing guarantees that Rust already establishes. | A proposed write cannot provide the fact that makes its own borrow safe. |
| [Verus](https://www.microsoft.com/en-us/research/publication/verus-verifying-rust-programs-using-linear-ghost-types/) | Rust checks linear permissions used in programmer-written proofs. A solver checks logical properties. | We can reuse the division of work while keeping proofs out of Alunan source. |

An SMT solver checks whether some assignment of values satisfies a
logical formula. For a borrow, ask whether a **violation** is possible.
A proof that the formula has no solution rules out that conflict.
A solution supplies a candidate example. With incomplete program facts,
check that the example is reachable before reporting it as a real bug.
An [unknown answer](https://docs.rs/z3/latest/z3/enum.SatResult.html)
leaves the obligation unproved.

## Three checks on the same inputs

The [Rust probe](borrow-constraints/probe.rs) models one possible
invalidation at a time. It starts just after the access. A read of
the original view keeps the loan live. A return or replacement of
the view stops that path. The probe treats subsequent branches as
independent choices. It supplies conditions for selecting the loan
and reaching the access separately.

1. **Ask Z3 every time.** Build a Boolean expression for whether
   a read is reachable and combine it with the conditions. For a
   graph with N points, propagate backward for N rounds starting
   with no known reads. Any reachable read has a path without
   repeated points in this model. A cycle with no read stays false.
   A bare equation such as `live = live` would also allow true.
2. **Check the graph first.** Traverse successors until a read is
   found or all reachable points are exhausted. Reject inconsistent
   combinations of the same immutable Boolean. Send the remaining
   numeric questions to Z3.
3. **Also follow comparisons.** For each strict comparison `a < b`,
   look for a chain of `<` or `<=` leading from `b` back to `a`.
   Such a chain makes the conflict impossible. Pass unresolved
   questions to Z3, including sums.

For example, consider the [conditional borrow](../adr/0054-borrow-conditions.md).

```text
let line = if index < mid { left.bytes() } else { right.bytes() }
if mid <= lower && lower <= index {
    left.clear()
}
inspect(line)
```

A later read exists. The clear could affect the borrowed view only
when `index < mid <= lower <= index`. Method 3 rules that out by
following the comparisons. Changing `<` to `<=` allows equality.
Assigning a fresh value to `index` before the clear can also break
the chain. Use the identity of each value at its use site.

For grep, the outer guard and the early return establish
`start + pattern.len() <= line.len()` in mathematical integers.
Together with `i < pattern.len()`, this rules out
`line.len() <= start + i`. The sum fits because the line length
fits. The probe checks that implication over unsigned 64-bit inputs
and accepts a counterexample when the inner comparison allows equality.
The [full loop experiment](indexing.md) checks the surrounding arithmetic.

## Results

All three methods agreed on 12 loan cases and two offset cases.
The first seven cover last use, replacement, loops and Boolean choices.
The next five vary the numeric guards. The final two check the offset.
With the solver work limit set to one, the transitive comparison
returned `Unknown`. Alunan must reject that use if no other proof succeeds.

| Method | Z3 calls per batch | Median per batch |
| --- | ---: | ---: |
| Ask Z3 every time | 14 | 1,037 µs |
| Graph and Boolean checks first | 7 | 697 µs |
| Also follow comparisons | 5 | 516 µs |

I timed 31 release-mode batches after one warmup on an Apple M4 Pro
with Rust 1.96.1, the [Rust bindings](https://docs.rs/z3/0.25.0/z3/struct.Solver.html)
0.25.0 and native Z3 5.5.0. Each batch builds its formulas and shares
a fresh solver across independent queries using `check_assumptions`.
The native thread context is already warm. The timings exclude
parsing, finding candidate loans and producing diagnostics.

The solver baseline builds a formula for each small graph. Other
encodings and batching strategies can have different costs. This
sample deliberately contains two cases the extra comparison rule
can solve. I would wait for evidence that those cases recur in real
functions before maintaining that rule in the compiler.

Two more tests compare 729 three-point graphs against the Boolean
encoding and 729 sets of comparisons over three variables against
all 27 assignments of three ranks. These checks cover the small
models. They do not address reborrows, arbitrary cycles with changing
values, or whether the compiler extracts every required fact.

## Reproduce

```sh
cd docs/research/borrow-constraints
./run.sh test --locked
./run.sh run --release --locked
```

The [launcher](borrow-constraints/run.sh) uses the native library
from the same pinned Python wheel as the previous experiments.
On arm64 macOS the linker found the library, but the executable
initially failed to load it. The launcher sets the runtime search
path to that wheel's library directory for this experiment. A release
compiler still needs a [distribution plan](../adr/0040-compiler-distribution.md)
for any solver it ships.
