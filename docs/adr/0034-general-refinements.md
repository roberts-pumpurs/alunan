# 0034. Prove conditions on ordinary values

Status: Proposed

## Context

Can grep accept a pattern with a trailing line feed? Search the
[pilot](../../examples/grep.alu) for `matches(pattern`. The guard in
`main` relies on `matches` testing the last possible offset. Changing
`<=` to `<` in the outer loop breaks that promise. Every read stays
in bounds.

Search for `SearchPattern` to find the rule and its callers. Follow
`validPattern` to the check and `matches` to the code that scans the
bytes. A search for a constructor alone would miss callers that
establish the rule through ordinary control flow.

## Proposal

Let authors describe which values a function accepts or returns.
Have the compiler check the code without asking for proof scripts,
loop annotations or solver hints. The [automatic checking experiments](../research/automatic-refinements.md)
show two useful cases. The checker can derive bounds from ordinary
control flow. It can also remember that a particular validator
accepted the same immutable bytes.

```text
fn validPattern(p: Bytes) -> Bool {
    p.len() > 0 && !matches(p, b"\n")
}

type SearchPattern = { p: Bytes | validPattern(p) }

fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>
```

Try this call in the pilot.

```text
let pattern = argv[1]
if !validPattern(pattern) {
    return fail(b"grep: expected a nonempty pattern without a newline")
}
let checked: SearchPattern = pattern
let result = search(checked, alloc)
```

The branch establishes the condition at the typed binding. The binding
reuses the same shared view. It adds no scan, allocation or tag.
Keep the binding here so a text search finds where the fact is needed.
Whether callers can omit it remains open.

Require predicates to terminate, have no effects and depend only on
the supplied values. A shared borrow protects the bytes. A refill
invalidates the fact about their contents. An earlier open cannot
establish that the host will allow another open.

## A stronger guarantee to investigate

The validator defines the policy. A bug in `matches` can still admit
a trailing line feed. To catch that bug, the checker needs an
independent account of what `matches` means.

```text
fn matches(line: Bytes, pattern: Bytes) -> Bool
    ensures result == contains(line, pattern)
```

Define `contains` independently of the search algorithm. Some starting
offset must fit the whole pattern, and every byte at that offset must
equal its counterpart. An empty pattern fits at offset zero. Only
`search` requires a nonempty pattern.

The equality in `ensures` matters. A promise that a true result
identifies a real match would let `matches` always return false.
The caller needs the reverse direction to rule out a line feed.

The [original Dafny experiment](../research/general-refinements.md)
needed help to verify this stronger promise. The outer loop must rule
out every earlier start. The inner loop must remember that every byte
before `i` matched. Keep this as a test of automatic inference.
Leave the stronger promise out of the pilot until the compiler can
check it without handwritten proofs.

## When automatic checking fails

Check every written contract. A caller can use the contract without
reading the body. Bound the work per function. Distinguish a known
counterexample from an inconclusive check. Report the missing fact
and its location in either case. Follow [ADR 0032](0032-compile-time-enforcement.md)
and reject an unproved requirement. A programmer can make a relation
clearer in ordinary code or write an explicit check with a failure
path. Never add a hidden runtime test.

## Checked paths

[ADR 0033](0033-checked-paths.md) gives a checked name a private
constructor. General refinements offer another way to establish its
spelling. Suppose a writer has checked a directory component and
a filename stem. It writes the directory, a slash, the stem and
`.log` into a caller's buffer. If the compiler can infer which bytes
the writer stored, it can derive the [Logs rule](0029-scoped-io.md)
without scanning the completed name.

Keep scope and grant identities distinct. Proof of a spelling
cannot supply a grant. The host still checks confinement and access
on every open. The writer still has to handle insufficient space.

## Prototype checks

1. Reject an invalid index at the read. Run a separate behavior test
   for the skipped offset. A checker that supports the stronger
   contract should reject the skipped offset at the final `false`.
2. Remove the guard in `main`. Report the missing facts at the
   `SearchPattern` binding. Restore it and inspect generated code
   for a second scan.
3. Prove the log writer's byte layout. Reject an unchecked stem.
   Count checks of the components and the completed name separately.
4. Measure clean and incremental checks. Edit a loop body while
   preserving its contract, then weaken that contract. Compare which
   callers need checking again and record any proof that exceeds
   the work limit.
