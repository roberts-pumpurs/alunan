# 0011. Require memory safety without a garbage collector

Status: Accepted

## Decision

Alunan must guarantee memory safety. Ship the language without a garbage
collector. The compiler must reject code when it cannot establish that
borrows remain valid and accesses are compatible. Rejecting some safe
programs is an acceptable cost.

The guarantee covers use after free, double free, uninitialized reads,
out-of-bounds access and data races. A proof that a buffer is still alive
does not prove an index lies within it. The policy for indices known only
at runtime remains open. Any accepted operation must prevent an invalid
access.

## Can grep refill this buffer?

Search for `find(` in the [grep pilot](../grep.md) once it has a matcher
that returns a view. In this example, `hit` refers to bytes in `buf`.

```text
let hit = find(buf, pattern)
refill(buf)
printMatch(hit)
```

Follow the return type of `find`, the access required by `refill` and the
last use of `hit`. If the refill releases the storage, the final read would
use freed memory. Even an in-place refill could print different bytes.
The [proposed borrowing rules](../research/borrowing.md) reject both cases.
The second case illustrates an extra guarantee about stable views.

## Checks for candidate designs

- Reject a function that returns a view into its own temporary buffer.
- Reject releasing storage twice or resetting an arena while a later read
  still depends on it. Passing an [explicit allocator](0004-allocation.md)
  alone cannot prove that a reset is safe.
- Check the same lifetime rules when a callback stores the view or a
  [suspended write](0005-suspension.md) still needs it.
- Allow the caller to keep a match in independent storage. Any dynamic
  allocation needed for that copy must remain visible as `Alloc`.

## What remains open

The [ownership research](../research/ownership-alternatives.md) compares
ways to enforce these requirements. We have yet to choose an ownership
model, lifetime syntax or how to check code that interacts with foreign
functions. The Rust implementation of the compiler cannot establish these
properties for the programs it compiles.
