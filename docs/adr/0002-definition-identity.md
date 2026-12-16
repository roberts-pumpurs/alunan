# 0002. Give each resolved definition a content address

Status: Accepted for the prototype

## Problem

Renaming [`matches`](0001-typed-effects.md) changes the text of `report`
but preserves its behavior. Replacing a substring test with a prefix test
leaves the text of `report` untouched but changes its output. Which edits
should change the identity of `report`?

## Decision

Resolve names against the current checkout. Compute a function's address
by hashing its declared type, including effects, and its resolved body.
Represent parameters by position and calls by the addresses of their
targets. Exclude the function name, parameter names, comments, formatting
and source locations. Give built-in operations distinct, stable identities.

This follows [Unison's definition model](https://www.unison-lang.org/docs/tour/_big-technical-idea/).
The address identifies a particular implementation. Two ways to compute
the same answer can have different addresses.

## Keep two versions in memory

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

## What changes after an edit?

```sh
rg -n 'fn matches|matches\(|report\(|search\(|fail\(' examples/grep.alu
target/debug/alunan check examples/grep.alu --trace
cargo test --locked definition_addresses
```

Search finds the calls in `validPattern` and `report`. Follow
`SearchPattern` to see why changing the predicate also affects
`search`. Requiring a prefix changes five addresses in the pilot.
Only `fail` keeps its address. An address alone does not explain the
dependency, so the trace prints the current name beside each address.

The [encoder](../../src/adr_0002_definition_identity.rs) hashes the checked
graph after proof erasure. It includes local types, parameter positions,
ownership, declared effects, return sources, predicates, numeric bounds,
handler bindings and control flow. Operations use their typed variants.
Calls, installed methods and contract helpers contribute addresses in
reference order. An edit that leaves this graph and signature unchanged
can keep the address.

For a recursive group, start at the member being addressed. Number the
members on first reference and visit them in that order. Encode internal
edges by those positions and external edges by address. This handles
[mutual tail calls](../../tests/programs/mutual-tail.alu) without sorting
by source name. Self tail calls already lower to jumps.

The `v1:` output is local to the compiler build. BLAKE3 hashes the Rust
encoding with the checker fingerprint, including the toolchain and target.
A rebuild of the same source with the same compiler recovers the addresses.
Publishing portable addresses would need a stable encoding. The pilot
covers scalar and byte functions, buffers, built-in errors and simple
effect interfaces. The trace omits functions that depend on unsupported
signatures such as nominal records, file policies and callback parameters.
Their local declaration numbers cannot identify them across builds.
