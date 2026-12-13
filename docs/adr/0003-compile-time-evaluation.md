# 0003. Evaluate ordinary functions at compile time

Status: Proposed

## Problem

A fixed search pattern can be known during compilation. A pattern supplied
on the command line arrives later. Can we use the same search code in both
places without letting a build read standard input or print matches?

## Proposal

Let a programmer mark an expression for evaluation during compilation.
Follow [Zig's `comptime` example](https://ziglang.org/documentation/master/#comptime)
and use the same function body at both stages. Report an error if the
compiler cannot produce a value.

Start with byte literals, booleans and calls to ordinary functions. Require
known inputs and no remaining effects. Give evaluation a step limit so a
slow calculation produces a diagnostic at the request site. An empty effect
set alone says nothing about how long a calculation takes.

| Expression in pseudocode | Expected result |
| --- | --- |
| `comptime matches("bark", "ark")` | Embed `true`. The runtime call agrees. |
| `comptime matches("bark", argv[1])` | Reject it. Identify the argument known only at launch. |
| `comptime report("bark", "ark")` | Reject it. Identify the unhandled `Output` effect. |
| `comptime report("oak", "ark")` | Reject it for the same reason, even though the line would produce no output. |

## What the compiler must remember

Change [`matches`](0001-typed-effects.md) to check a prefix and rebuild
without clearing the cache. The embedded answer must become `false`, just
as in a clean build. Reusing the result based on the signature would give a
stale answer. Record the [definition addresses](0002-definition-identity.md)
used by the evaluation along with its inputs.

## Where to stop

Computing a value once leaves a constant in the program. Generating code
for each distinct argument can leave many copies of a function. The
[Rust compiler guide](https://rustc-dev-guide.rust-lang.org/backend/monomorph.html)
describes the build time and size cost of generating specialized copies.

Before using compile-time parameters for generics, compare a shared matcher
with versions specialized for 1, 10 and 100 fixed patterns. For each set,
give both programs the same input and check that they select the same
lines. Record build time, stripped bytes and bytes scanned per second.
