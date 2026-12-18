# 0061. Check the graph first and use Z3 for unresolved arithmetic

Status: Accepted

## Context

Why can grep clear `pending` after the write? Can `start + i` run
past the last byte?

```sh
rg -n 'pending\.bytes|report\(line|pending\.clear|pattern.len\(\) >|start <=|i < pattern|start \+ i' examples/grep.alu
```

Follow the view through `report`. The next iteration replaces it
before another read. For the offset, follow the early return and
both loop guards. They establish that the pattern fits at `start`
and that `i` lies inside the pattern. Together they imply
`start + i < line.len()`.

## Decision

1. Use the [shared graph](0060-loan-analysis.md) to track live loans,
   moves and outstanding owners. Check consumption on every required
   exit, even after the last borrow ends.
2. Resolve [repeated Boolean choices](0053-conditional-borrows.md)
   directly. Use the identity of the immutable value. The same
   spelling can refer to a different value on the next iteration.
3. Use Z3 through its Rust bindings for unresolved mathematical
   questions. Ask whether facts established before an operation allow
   a violation. Only an unsatisfiable query rules out that violation.
4. Share this reasoning across borrow conflicts, refinements,
   [indexing](0041-indexing-and-arithmetic.md) and arithmetic used
   to check [termination](0045-termination.md). Each check defines
   the property it needs.
5. Represent expressions, value identities and source sites in
   Alunan's own data structures. Translate to Z3 at the point of
   the query. Keep solver objects out of the typed graph.
6. Reject an unproved safety requirement when the [work limit](0034-general-refinements.md)
   runs out. Explain which fact is missing. Report a counterexample
   only when the compiler can establish that it is reachable.
   Add no hidden runtime check or proof annotation.
7. Keep this design until measurements on real programs show that
   solving causes a performance problem. Before adding a specialized
   algorithm or evaluating another solver, identify the costly
   queries and measure their share of a complete check.

## Consequences and checks

An agent can find the facts in source but may need to combine several
guards. Point to those guards and the operation in a diagnostic.
Keep the checks in [`alunan check`](0058-tooling-defaults.md). Users
need no solver settings. The compiler distribution must make Z3
available to the checker. The experiment's local library path is
specific to the research setup.

Run the [Rust experiment](../research/borrow-constraints.md). The
graph and Boolean checks resolved seven of fourteen cases directly.
Following chains of comparisons saved two more queries in that
sample. The experiment did not measure complete compiler runs.
Leave that optimization in the experiment. Check that relaxing the
inner bound to `i <= pattern.len()` exposes an invalid offset and
that exhausting the solver budget reports an inconclusive proof.

## Selecting the first arithmetic query

A function without a cycle uses the target word width and fixed
array lengths in its first query. A function with a cycle starts
with symbolic bounds. Both use the same graph rules and proof budget.
If the symbolic query fails and the function declares fixed arrays,
retry the group with the declared lengths and target word width.
Only an unsatisfiable violation query discharges the group. Otherwise
check each site with the remaining budget.

Why does [SHA-1](../../examples/handshake-digest/src/lib.alu) benefit? Search for
`tail` and follow the two compression calls. A symbolic length below
128 can make the second slice invalid. The declared length rules out
that case. The [matcher](../../examples/line.alu) takes two slices
and declares no arrays. Retrying its loops at full word width can
consume the budget before the checker finds a failing increment.

Run `cargo test --locked target_proofs` for 24 combinations of
array length and index across two branches and a loop that writes
two arrays. The [timing experiment](../research/pilot-baseline.md#checking-fixed-arrays-without-loops)
compares the query strategies.

## Separating arithmetic from loop progress

If the ordered counter proof fails, check the remaining arithmetic
together before trying [counter repetition](0045-termination.md#when-either-counter-can-grow).
Keep the word size symbolic. The maximum word must fit the largest
`usize` literal in the function. For example, `i < 10` permits adding
one even when the solver has yet to select a concrete word size.

A failed group still needs individual checks. Run
`cargo test --locked loop_progress` to see both failing subtractions in
[the invalid reduction](../../tests/programs/loop-progress-sum-underflow.alu).
The [experiment](../research/termination.md#grouping-loop-checks) includes
a matcher edit that exhausted the budget with a concrete word size.

## Repeat a proof after a cache hit

Can checking the named WebSocket client first change the proof of
an IPv6 index in the server?

```sh
rg -n 'fn ipv6|data\[0\]|groups' src/library/uri.alu
rg -n 'transfers\(|with_z3_config|fresh_const' src/adr_0061_constraint_checking.rs
cargo test --locked websocket_package_proves_decimal_ports
```

Follow the length guard before the first index. The checker groups it
with the loop and the final slice. When that group consumed the entire
budget during a Linux build, the diagnostic identified the first index.
The same graph passed on retry with earlier checks cached.

Each uncached function now gets a fresh Z3 context. Earlier queries
can no longer change the allocation of solver symbols for this graph.
This costs one context setup per uncached function. The initial fix kept the
five-second budget. [ADR 0177](0177-proof-work.md) replaces elapsed
time with a solver work limit. Both reject inconclusive results.

In a cold x86-64 Linux target check, the four copies of the IPv6 loop
took 657 to 723 ms each. Search the trace for `ipv6` and
[decimal](0166-unsigned-products.md#checking-the-same-loop-in-several-binaries)
to compare the two loops.
