# 0002. Give each resolved definition a content address

Status: Proposed

## Problem

Renaming [`matches`](0001-typed-effects.md) changes the text of `report`
but preserves its behavior. Replacing a substring test with a prefix test
leaves the text of `report` untouched but changes its output. Which edits
should change the identity of `report`?

## Proposal

Resolve names against the current checkout. Compute a function's address
by hashing its declared type, including effects, and its resolved body.
Represent parameters by position and calls by the addresses of their
targets. Exclude the function name, parameter names, comments, formatting
and source locations. Give built-in operations distinct, stable identities.

This follows [Unison's definition model](https://www.unison-lang.org/docs/tour/_big-technical-idea/).
The address identifies a particular implementation. Two ways to compute
the same answer can have different addresses.

## Try two versions in memory

Keep both versions while running this experiment. Use the same output
handler for the two calls.

| Edit | Expected result |
| --- | --- |
| Rename `matches` to `accepts`, update its caller and rename `pattern` to `needle` | Both function addresses stay the same. |
| Replace `contains` with `startsWith` and resolve again | Both addresses change. An unrelated function keeps its address. |
| Clear the name index and call each saved version of `report("bark", "ark")` by address | The original writes `bark`. The new version writes nothing. |
| Delete the build database and rebuild the edited checkout | The compiler recovers the new addresses and behavior from source. |

[Git holds the source of truth](0000-first-compiler.md). An old address
alone cannot recover deleted code. To run an old version after clearing the
database, rebuild its source. We can use content addresses without adopting
[Unison's database workflow](https://www.unison-lang.org/docs/language-reference/name-resolution-and-the-environment/).

## Consequences

Changing a helper can change every caller's address. A caller's previous
type check can still be valid if it depended only on the helper's unchanged
signature. In contrast, a [compile-time call](0003-compile-time-evaluation.md)
depends on the implementation it ran. Track what each compiler step reads.
Native builds also depend on the compiler version, target and flags.
[Go's build tool](https://go.dev/src/cmd/go/internal/work/buildid.go)
distinguishes the inputs to a build step from the bytes it produces.

Keep the experiment to functions without recursion. Mutually recursive
functions would each need the other's address first. Before publishing
addresses, decide how to [hash a group of recursive definitions](https://www.unison-lang.org/docs/language-reference/hashes/)
and version the encoding.
