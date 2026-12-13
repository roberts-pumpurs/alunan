# 0013. Mark ownership transfers and aggregate copies in source

Status: Accepted

## Context

Can grep refill a buffer after handing it to a writer? A reader should
be able to see whether the caller gave up the buffer or lent it to the
writer. A second question arises when grep saves a header. Does the
assignment duplicate the entire array?

## Decision

Write `move` to transfer an existing owned value. This applies to
assignments, function arguments and returns. The compiler rejects later
uses of the moved value. A newly produced value can go straight to its
destination because no previous binding loses ownership.

Only primitive scalars and shared references copy implicitly. Write
`copy` to duplicate a copyable aggregate, including a struct or array.
Both bindings remain usable. A shared reference copies the reference
itself. The underlying bytes stay in place. Exclusive mutable references
cannot be copied.

## Reading the call site

Each example starts with fresh bindings. Assume `buf` owns its storage
and `header` is a copyable byte array.

| Expression | What the caller can do afterward |
| --- | --- |
| `submit(move buf)` | The writer takes ownership. The caller cannot refill that buffer. |
| `inspect(&buf)` | The caller can refill the buffer after the last use of the shared borrow. |
| `refill(&mut buf)` | The caller retains ownership and regains access when the exclusive borrow ends. |
| `let saved = copy header` | The caller can change the original array without changing the saved bytes. |
| `submit(makeBuffer())` | The writer takes the newly created buffer directly. |

Search for `move buf` to find where the binding gives up ownership. Search
for `copy header` to find deliberate copies. Follow the type declaration to
learn the size of the array. These keywords describe what the source
permits. The compiler can eliminate a physical copy if behavior stays the
same.

## Checks for the prototype

1. Reject `submit(buf)` when the writer takes ownership. Accept
   `submit(move buf)` and reject a subsequent use of `buf`.
2. Reject `let saved = header` even for a four-byte array. Accept
   `let saved = copy header`. The same rule applies to a 64 KiB array.
3. Accept `let saved = count` for an integer and allow reuse of `count`.
   Repeat with a shared reference and enforce the original borrow's lifetime.
4. Reject `copy buf` for a buffer that uniquely owns an allocation.
   Creating independent storage requires a separate operation subject to
   the [allocation rules](0004-allocation.md).

The rule for declaring a user-defined type copyable remains open.
