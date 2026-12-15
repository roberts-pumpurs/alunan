# 0007. Declare effects on public and private functions

Status: Accepted

## Context

An agent reviewing the grep matcher should be able to tell from its
signature whether it can write to the terminal or allocate memory. If the
compiler inferred a private helper's effects from its body, adding a debug
write could change what the helper requires without changing its signature.

## Decision

Every function declares the effects it can pass on to its caller. The same
rule applies to public and private functions. Omitting `needs` declares an
empty effect set.

```text
fn matches(line: Bytes, pattern: Bytes) -> Bool
fn report(line: Bytes, pattern: Bytes) -> Result<Unit, WriteError> needs Output
```

The compiler computes the effects required by the body and checks them
against the declaration. If `matches` calls `report` without handling
`Output`, reject the call and identify the missing effect. Follow
[ADR 0057](0057-contract-diagnostics.md) when explaining the error.
Only a source edit can change the contract.

A function can still [handle a service locally](0001-typed-effects.md).
For example, a test with no `needs` clause can run `report` with the
`BrokenPipe` handler because that handler needs no effects. A handler
that grows a list would leave [`Alloc`](0004-allocation.md) visible to
the caller.

## Reading and searching the code

A text search for `Output` finds functions that declare it by name.
For a generic function such as [`scan<E>`](0001-typed-effects.md), the
signature says `needs Input, Stall, E`. To know whether a particular call can
print, follow the callback passed at that call. The compiler can infer
the value of `E` because the signature explicitly says where it comes from.

## Checks for the prototype

1. Add an unhandled write to a private matcher. Reject it at the write
   even if every caller already declares `Output`. Repeat with a public matcher.
2. Pass a printer to `scan` inside a function declaring only `Input, Stall`.
   Report the missing `Output` at the call. Accept a counter in its place.
