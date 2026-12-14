# 0034. Prove conditions on ordinary values

Status: Proposed

## Context

Can grep accept a pattern with a trailing line feed? Search the
[pilot](../../examples/grep.alu) for `matches(pattern`. The guard in
`main` relies on `matches` testing the last possible offset. Changing
`<=` to `<` in the outer loop breaks that promise. Every read stays
in bounds.

With the proposal below, search for `SearchPattern` to find the rule
and its callers. Follow `validPattern` and the `ensures` clause on
`matches` to see why the guard suffices. To audit the implementation,
read the loop invariants. A search for a constructor alone would miss
callers that establish the rule through ordinary control flow.

## Proposal

Let programmers define a type by giving a base type and a condition
on its values. Allow conditions to refer to other arguments, results
and individual bytes. Try this syntax on the pilot.

```text
spec fn validPattern(p: Bytes) -> Bool {
    p.len() > 0 && !contains(p, b"\n")
}

type SearchPattern = { p: Bytes | validPattern(p) }

fn matches(line: Bytes, pattern: Bytes) -> Bool
    ensures result == contains(line, pattern)

fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>
```

Define `contains` independently of the search algorithm. Some starting
offset must fit the whole pattern, and every byte at that offset must
equal its counterpart. An empty pattern fits at offset zero. Only
`search` requires a nonempty pattern.

The equality in `ensures` matters. A promise that a true result
identifies a real match would let `matches` always return false.
The caller needs the reverse direction to rule out a line feed.

```text
let pattern = argv[1]
if pattern.len() == 0 || matches(pattern, b"\n") {
    return fail(b"grep: expected a nonempty pattern without a newline")
}
let checked: SearchPattern = pattern
let result = search(checked, alloc)
```

At the typed binding the checker has both facts. The length test
rules out zero. The contract on `matches` rules out a line feed.
The binding reuses the same shared view. It adds no scan, allocation
or tag. Keep the binding in this example so a text search finds
where the proof is needed. Whether callers can omit it remains open.

## What must the author prove?

Check each function against its written promises. A caller can use
those promises without reading the body. A `requires` clause places
an obligation on the caller. An `ensures` clause places one on
the implementation. The refined parameter above is shorthand for
requiring `validPattern(pattern)` on entry.

A loop invariant states what holds before the first iteration and
what each iteration preserves. Try these two on `matches`.

| Loop | Fact to preserve |
| --- | --- |
| Outer | Every offset before `start` has failed. |
| Inner | The first `i` bytes at `start` match the pattern. |

Allow named proof helpers for steps the checker cannot infer. Keep
specifications and proofs pure and terminating. Erase them before
code generation. An ordinary call to `matches` still examines bytes
at runtime. A shared borrow protects the facts about those bytes.
After a refill, the new contents need their own proof.

Check every written contract. Distinguish a counterexample from an
inconclusive proof. Give proof search a work limit and report the
failed obligation in either case. Follow [ADR 0032](0032-compile-time-enforcement.md)
and reject an unproved requirement. A programmer can add a proof or
write an explicit test with a failure path.

## Checked paths

[ADR 0033](0033-checked-paths.md) gives a checked name a private
constructor. General refinements offer another way to establish its
spelling. Suppose a writer has checked a directory component and
a filename stem. It writes the directory, a slash, the stem and
`.log` into a caller's buffer. If the writer proves what bytes it
wrote, the checker can derive the [Logs rule](0029-scoped-io.md)
without scanning the completed name.

Keep scope and grant identities distinct. Proof of a spelling
cannot supply a grant. The host still checks confinement and access
on every open. The writer still has to handle insufficient space.

## Prototype checks

The [Dafny experiments](../research/general-refinements.md) give us
a baseline for proof annotations and rejected edits. Repeat them in
a Rust prototype before choosing a solver or final syntax.

1. Reject the skipped offset at the return of `false`. Reject an
   invalid index at the read. Point to the relevant contract or bound.
2. Remove the guard in `main`. Report the missing facts at the
   `SearchPattern` binding. Restore it and inspect generated code
   for a second scan.
3. Prove the log writer's byte layout. Reject an unchecked stem.
   Count checks of the components and the completed name separately.
4. Measure clean and incremental checks. Edit a loop body while
   preserving its contract, then weaken that contract. Compare which
   callers need checking again and record any proof that exceeds
   the work limit.
