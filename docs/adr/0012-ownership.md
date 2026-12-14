# 0012. Use Rust-style ownership and borrowing

Status: Accepted

## Context

Grep finds a match in an input buffer. Can it overwrite the pattern
before printing the match? Can it refill the buffer? A reader should be
able to answer both questions by finding the function signature and the
last use of the match.

## Decision

Each owned value has one owner. A move transfers ownership. The old
binding can no longer supply that value. [ADR 0014](0014-explicit-cleanup.md)
replaces the original scope-based destruction rule. The owner must now
release the resource explicitly or transfer it on every normal exit.

Allow multiple shared borrows or one exclusive mutable borrow of the same
storage at a time. The compiler tracks each borrow through its last use on
each control flow path. Ending a borrow lets the owner reuse the storage.
It does not release the storage.

When a function returns a borrowed view and has multiple borrowed inputs,
name the lifetime relationship in the signature. A single unambiguous
input can supply the lifetime without an annotation.

## Reading the signature

Search for `fn find`. The [`from` clause](0024-permission-aliases.md)
connects the result to the buffer. The pattern has an independent lifetime.

```text
fn find(buffer: &[u8], pattern: &[u8]) -> Option<&[u8] from buffer>
```

The caller can overwrite the pattern after the call. To see when it can
refill the buffer, follow the returned view to its last use, including
any callback or [suspended write](0005-suspension.md) that retains it.
This takes more reading than finding a closing brace, but lets the caller
reuse the buffer in the same block.

## Checks for the prototype

1. Accept a pattern change before printing the match. Reject a buffer
   refill at the same point. Accept the refill after the final print.
2. Move an owned buffer to a writer. Reject a later read through the
   original binding.
3. Reject an early return through `?` that bypasses the writer's only
   release of the buffer. Verify that the corrected writer releases it once.

The [Rust experiment](../research/borrowing.md) and [ownership alternatives](../research/ownership-alternatives.md)
explain the choice. [ADR 0013](0013-moves-and-copies.md) describes
how callers make ownership transfers visible.
