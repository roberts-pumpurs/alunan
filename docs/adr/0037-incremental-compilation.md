# 0037. Reuse a compiler answer while its inputs agree

Status: Accepted

## Context

If `matches` starts checking prefixes, which results can grep reuse?

```sh
rg -n 'matches\(|validPattern|SearchPattern' examples/grep.alu
```

Read both callers. `report` uses the matcher to decide what to print.
`validPattern` uses it to reject line feeds. Follow `SearchPattern`
to the guard in `main` and the argument of `search`. The search finds
source dependencies. It cannot say which compiler tasks used a signature
and which evaluated code. The [Salsa experiment](../research/incremental-compilation.md)
shows why the difference matters.

## Decision

Keep checking and interpretation as ordinary Rust functions over the
[typed graph](0036-compiler-architecture.md). Start with Salsa to track the
inputs and results of file parsing, declaration lookup, signature
resolution, body resolution and checks per function. Leave individual
expressions inside the function check.

Give each query all external inputs through the database or its
arguments. For example, a query that opens a file directly could
return a stale answer after an edit. Let the driver supply changed
text and run queries against one consistent revision.

### Keep three questions separate

| Question | What the compiler uses |
| --- | --- |
| What does this call name in this checkout? | A declaration ID assigned during resolution. Keep it across body edits. Resolve again if a relevant lookup changes. |
| Is the old answer still valid? | The query and its arguments locate a candidate. Validate the answers it read. |
| Which exact implementation would run? | The [content address](0002-definition-identity.md) includes the resolved body and its dependencies. |

A rename can require fresh resolution even if both versions would
have the same content address. If matching a declaration across edits
is ambiguous, assign a fresh ID. Preserve distinct types and grants
even when their implementations happen to match.

### Follow the reads

1. Reparse a changed file. Separate declarations, bodies and source
   locations. Store a diagnostic against the operation that caused
   it. Look up the current source span when printing it. A line shift
   should update diagnostics without forcing a new ownership check.
2. On demand, validate the previous reads in execution order. If an
   answer changed, run the query again and replace its dependencies
   with the new reads. If the result stayed equal, stop propagating
   that change to consumers.
3. Check each body against its own declaration. Ordinary callers read
   the declared contract, including effects, lifetime relationships
   and refinements. A cached caller check never excuses an invalid
   implementation. Require successful checks for the current program
   before running it.
4. Track any implementation a task actually inspects. A proof that
   expands a predicate depends on its meaning, including helpers it
   expands. A [compile-time call](0003-compile-time-evaluation.md)
   depends on the code it executes. A native caller that inlines a
   helper depends on the copied body. Resolve calls in reused graphs
   to the current checked implementations.
5. Include settings that affect the answer, such as target arithmetic
   and proof budgets. Follow the [refinement rules](0034-general-refinements.md)
   for successful proofs. Recompute if a required input is unknown.

Provide a plain text trace on request. For example, after the prefix edit
a reader should be able to find both of these explanations.

```text
reuse check(report)         signature(matches) unchanged
rerun eval(validPattern)    body(matches) changed
```

The trace explains a build. Source files in Git remain sufficient to
recreate it. [ADR 0038](0038-cache-lifetime.md) describes how commands
reuse results across processes. Recursive content addresses remain open.

## Costs and checks

Checking a whole file again needs less bookkeeping. It also repeats
unrelated work when the grep functions and handlers share a file. Tracking
every expression would add more comparisons and storage. Measure the
per-function design against a clean check before adding finer queries.

- Replay the [edit sequences](../research/incremental-compilation.md)
  and compare each revision with a fresh build. Include error recovery.
- Rename the matcher and update its callers. Leave one stale reference
  and require a current diagnostic. Try a new declaration that changes
  a previously unsuccessful lookup.
- Change a predicate helper with the same signature. Revisit proofs
  that relied on its definition. Change a proof budget and verify that
  a previous inconclusive result cannot mask a successful retry.
- Keep a reused caller and run it after the prefix edit. It must use
  the new matcher. Delete the database and repeat the run.

## Move checks

A move error records two instruction sites. Resolve both ranges in
the current body when constructing the diagnostic. This lets a query
reuse an error across two independent line shifts.

The [comparison on lowered programs](../research/incremental-compilation.md#move-checking-on-real-functions)
found that preparing Salsa inputs for moves alone cost more than
repeating the pass. Run the direct check in standalone commands.
Skip the traversal when no instruction can move an aggregate. Continue
to measure other queries separately. Arithmetic and numeric borrow
proofs already benefit from [disk reuse](0038-cache-lifetime.md).
