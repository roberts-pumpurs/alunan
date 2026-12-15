# 0032. Prefer compile-time enforcement and reuse checked facts

Status: Accepted

## Context

Can grep append a hundred matches without comparing grant identities
or matching the same name a hundred times? Start with the
[source readability rule](0008-source-readability.md). Search for
`FsAppend<S, G>` and follow the handle back to its open. The repeated
`G` states the relationship. The location of the open tells the reader
whether the name passes through the host inside the loop.

## Decision

When the compiler establishes a guarantee, enforcing it must add no
runtime storage, comparisons or branches. A failed static requirement
is a compile error. Never silently insert a runtime test to make an
unproven call type-check.

When a fact depends on input the compiler cannot know, make validation
explicit. Let callers carry the result in a type and reuse it while the
fact remains true. A reader should be able to find the operation that
can fail and see what protects the result against invalidation.

| Fact | Where to establish it | How long it holds |
| --- | --- | --- |
| Two files share a [grant](0031-grant-identity.md) | Match their grant parameters at compile time | Through moves and borrows within the binding |
| Input contains [valid UTF-8](0025-bytes-and-text.md) | Check a literal at compile time or call `utf8` on input | While the checked bytes cannot change |
| An open is permitted by the host | Enforce the grant at the open | Use the resulting handle under its contract. A new open requires a fresh decision. |

The file handle and byte slice still occupy storage. The guarantee
adds no tag to either. A fallible operation still returns its error.
The [memory safety requirement](0011-memory-safety.md) applies even
when a check is expensive.

## Tradeoffs

Two separate grant bindings can refer to the same directory. Rejecting
a call that requires one grant can force the programmer to bind once
and pass that binding to both opens. In return, the signature explains
the restriction and the caller pays no comparison cost.

This principle leaves the choice of proof rules open. For example, the
compiler can understand an opaque checked path before it can reason
about arbitrary expressions in a path matcher. Evaluate new proof
rules against compile time, diagnostics and the source a reader must
follow. [Compile-time evaluation](0003-compile-time-evaluation.md)
remains a separate proposal for running ordinary code during a build.

## Checks for the prototype

1. Inspect generated code for a same-grant operation and its plain
   equivalent. Check layout as well as instructions. The
   [Rust experiment](../research/grant-identity.md) provides a baseline.
2. Reject a mixed-grant call even when the host happens to map both
   grants to the same directory.
3. Validate a dynamic input once. Pass the resulting view through
   two helpers and count no further validations of the same fact.
   Reject mutation of its source before the final use.
4. Open the same checked name twice under different host restrictions.
   The second open must still be able to fail.

## Erase proof storage

The compiler used to remove proof instructions but kept one slot
per proof in the interpreter frame and one unused declaration in C.
After checking, [compaction](../../src/adr_0032_compile_time_enforcement.rs)
renumbers locals once. It preserves the counter when the checker
forgets its old value at a handler installation.

Run `cargo test --locked static_erasure`. Replacing the count contracts
with plain `usize` leaves the interpreter frame sizes and generated C
unchanged. To compare the [larger program](../../tests/programs/count-bounds.alu)
before and after compaction, run these commands at `19066d2` and again
with the current compiler.

```sh
cargo build --locked --release
target/release/alunan dump-c tests/programs/count-bounds.alu > target/counts.c
wc -c target/counts.c
grep -Ec '^    [A-Za-z0-9_]+ v[0-9]+;' target/counts.c
```

On arm64 macOS the count fell from 83 local declarations to 73.
Generated C shrank from 9,102 to 8,941 bytes. These measurements
describe the C source. They say nothing about executable size.
