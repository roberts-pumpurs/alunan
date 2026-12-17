# 0103. Proof obligations and automatic discharge

Status: Proposed

The [line reporter prototype](../0136-lean-requests.md) checks the
conditional theorem against a separate specification and audits the
named proofs for transitive axiom dependencies. The
[matcher proof](../0137-matcher-totality.md) covers both loops.
The transition lemmas still require manual proofs.
[Automatic totality](../0180-automatic-totality.md) covers closed
acyclic functions with scalar and byte inputs and [counting
loops](../0184-counted-loops.md) with scalar state and an optional
early exit on a byte comparison. [Nested induction](../0188-nested-induction.md)
checks the inner and outer increments separately. [Consecutive loops](../0190-consecutive-loops.md)
use the actual exit state at each later header. [Caller frames](../0192-loop-callers.md)
keep the caller in the proof when a helper runs the loop. [Repeated
calls](../0195-repeated-loop-calls.md) can pass a scalar result into the next loop.
[Conditional calls](../0199-conditional-loop-calls.md) cover both arms after a comparison.
[Descending loops](../0200-descending-loops.md) can read bytes from the end.
[Distance to a target](../0201-distance-to-target.md) covers a loop that can count in either direction.
[Counter sums](../0208-counter-sums.md) allow an individual counter to increase when the sum decreases.
[Counter resets](../0210-lexicographic-descent.md) can decrease a lexicographic rank even when the sum increases.
[Byte search](../0215-byte-search-totality.md) checks two nested loops with short-circuit conditions and early returns.
[Entry guards](../0233-entry-guards.md) pass branch facts into the returns and the loop induction.
[Inner branches](../0243-inner-update-branches.md) check both reads before a two-byte step and justify each single-byte fallback.
[Nested search breaks](../0252-nested-search-break.md) carry the guard facts into the full-match test.
[Shared decisions](../0264-shared-search-decisions.md) require each incoming path to prove the bounds used at the join.
[Mutable receivers](../0269-usize-receiver-totality.md) with one unrefined `usize` field can enter a proof with the full target range.
[Finite cursor scans](../0271-finite-cursor-scan.md) check the restored count after each successful byte pull.
[Cursor induction](../0273-cursor-induction.md) covers the scan without an upper guard when both pulls test for zero before and after decrementing the count.
[Guarded induction](../0278-guarded-cursor-induction.md) proves the scan with a literal upper bound, including a billion, by checking both comparison outcomes.
[Both byte returns](../0281-cursor-byte-paths.md) must restore a smaller count even when the comparison is reversed or one path is longer.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

What proves the matcher checks the final possible starting position?
Search `rg -n 'while start|start \+=|pattern.len' examples/line.alu`.
Follow both loops. Index safety alone allows the outer guard to use
strict inequality and miss an exact match.

## Decision

Specify occurrence independently. There exists an offset with offset
plus pattern length at most line length and equal bytes at every
pattern position. Use mathematical lengths with representation bounds.
For the raw matcher include empty patterns. Apply caller restrictions
only when named in the theorem.

For deterministic total correctness require a result for every valid
input and the requested answer on every run, excluding stuck states,
abort and divergence. For nondeterministic code require all maximal runs
to terminate when claiming totality. Label conditional postconditions
as partial correctness. Treat reachability of a successful path as a
separate witness. Never infer totality from a theorem about returns.

Generate local goals for step validity, branch coverage, arithmetic,
callee premises, loop entry, preservation, exit and decreases. Use
reusable Lean lemmas about the step relation, simplification and
decidable arithmetic first. For a proved monadic view try Lean's
[verification condition generator](https://lean-lang.org/doc/reference/latest/The--mvcgen--tactic/Verification-Conditions/).
It needs specifications for the operations in that view. It cannot
interpret an arbitrary Alunan graph. Leave unresolved goals in the
author's proof project with source sites and hypotheses.

For the example, maintain that all earlier offsets failed and the first
i bytes at the current offset agree. Prove progress of the inner loop
by remaining bytes and the outer loop by remaining candidate positions.
Discharge machine subtraction and increment bounds before using natural
arithmetic. If the empty pattern returns early, prove that branch first.

## Evidence

Require a successful clean Lean check and inspect transitive axioms of
the exact declaration via Lean's environment. Default allow only
propext, Classical.choice and Quot.sound. List those used. Reject
sorryAx, custom axioms, native evaluation axioms and missing declarations.
Express service assumptions as theorem parameters. Run the final check
with trusted imports and tool configuration under the project's build
policy. The [Lean validation guide](https://lean-lang.org/doc/reference/latest/ValidatingProofs/)
explains why this still requires trust in tooling and elaboration.

## Acceptance

Change the guard to strict inequality. Require a failing witness with
equal nonempty strings. Try proving only the forward implication with
a constant false body. Require the exact equivalence goal to remain open.
Reject a helper proved with sorry even if its caller contains none.
