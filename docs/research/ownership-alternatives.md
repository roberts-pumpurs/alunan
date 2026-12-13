# Which input keeps a grep match alive?

Suppose the [grep pilot](../grep.md) calls `find(buffer, pattern)` to
search `bark\n` for `ark`. On success the caller gets a read-only
slice of `buffer` at byte offsets 1 through 3.
The pattern contains identical bytes in separate storage. Can the caller
release the pattern before printing the slice?

Try two more edits before printing. Releasing the buffer leaves a
dangling slice. Refilling it with `boat\n` leaves the storage live but
changes the match to `oat`. Alunan needs to prevent dangling reads at
compile time without garbage collection. Preserving the match across a
refill requires a stronger guarantee. The examples below use pseudocode.

## Which designs fit Alunan?

| Model | Earliest reuse of the pattern in this example | What the compiler must check |
| --- | --- | --- |
| [Rust with separate input lifetimes](borrowing.md) | After the call to `find` | Track which borrows remain active along each control flow path. |
| Hylo with a two-argument subscript | After the last use of the match | Track the projection and access to both inputs. |
| Austral with nested borrow blocks | At the end of the inner block | Track regions and verify that each path consumes every linear owner once. |
| Cyclone with separate regions | After the call to `find` | Verify that the storage is live. Ordinary aliases still allow a refill. |

I would prototype Rust's rules first. They let grep release the pattern
early and refill the buffer after printing, without an extra scope or a
copy. Austral is the strongest alternative if we want explicit end points
for borrows. Try its nested blocks on a write that can return early with
[`?`](../adr/0009-recoverable-errors.md). A linear checker must account
for the buffer on the error path too.

## Hylo projects both inputs

Hylo's mutable value semantics let a caller read part of a value in
place. A [subscript](https://hylo-lang.org/docs/user/language-tour/subscripts/)
can yield temporary access to that part. An ordinary function must
return an [escapable value](https://hylo-lang.org/docs/reference/specification/#escapability).

Write `let hit = find[buffer, pattern]` and search for `subscript find`.
Follow the `let` implementation to `yield` to see which bytes the caller
reads. Under [Hylo's projection rules](https://hylo-lang.org/docs/reference/specification/#projections),
the result projects both arguments even if every successful path yields
bytes from the buffer. Other readers can share both inputs. The caller
cannot release either input or refill the buffer before the last use of
`hit`. An `inout` projection would also exclude competing reads.

The compiler must track uses through aliases and captures to find where
the [subscript resumes](https://hylo-lang.org/docs/reference/specification/#yield-statements).
A reader has to follow those uses too. To release the pattern earlier,
write `bounds = locate(buffer, pattern)`, then `let hit = buffer[bounds]`.
Only the second operation projects the buffer. A refill between the two
lines would leave valid offsets into different text. Plain integer
offsets carry no borrow that would prevent that refill.

## Austral names the borrow in the result

Austral's [linear types](https://austral-lang.org/tutorial/linear-types)
require the caller to consume an owned buffer exactly once. A
[borrow block](https://austral-lang.org/tutorial/borrowing) temporarily
prevents the caller from using that owner. Give the buffer an outer
borrow named `B` and the pattern an inner borrow named `P`.

Search for `find` and compare the two input types, `&[Buffer[Nat8], B]`
and `&[Buffer[Nat8], P]`, with the successful result `Span[Nat8, B]`.
Austral's [getSpan](https://github.com/austral/austral/blob/0962d2a8a5d77f7daacd7f696819520733f4897d/standard/src/Buffer.aui#L195-L204)
preserves the buffer's region. Declare an optional result inside `B`.
Enter `P` and assign the result of `find` to that variable.
After `P` ends, release the pattern and print the match. The span cannot
escape `B`. Even after the last print, the caller must end `B` before
borrowing the buffer for a refill or consuming it to release storage.

The compiler checks region scope and [consumption across branches and loops](https://austral-lang.org/spec/spec.html#linearity).
The [compiler source](https://github.com/austral/austral/blob/0962d2a8a5d77f7daacd7f696819520733f4897d/lib/TypeSystem.ml#L20-L23)
allows copies of read spans and classifies mutable spans and write
references as linear. The [published specification](https://austral-lang.org/spec/spec.html#write-ref)
instead calls write references freely copyable. Under the compiler's
rule a caller cannot copy a write reference to create a second writer.
The compiler relies on the
[unsafe buffer implementation](https://github.com/austral/austral/blob/0962d2a8a5d77f7daacd7f696819520733f4897d/standard/src/Buffer.aum#L473-L492)
to check bounds at runtime and construct the span from the right address.

## Cyclone keeps storage live

Use Cyclone's [lexical regions](https://cyclone.thelanguage.org/wiki/Introduction%20to%20Regions/)
without its garbage-collected heap. Allocate the buffer in region `B`
and the pattern in `P`. In the result type of `find`, mark the slice
pointer with region `B`. The
[compiler checks](https://cyclone.thelanguage.org/wiki/Type-Checking%20Regions/)
that `B` is live at each dereference. The caller can close `P` before
printing. Closing `B` frees all its allocations together.

Search for `region` to find the release point. Then follow writable
aliases to `refill`. Cyclone treats [aliasing permission](https://cyclone.thelanguage.org/wiki/Pointers/)
separately. With ordinary aliasable pointers, grep can still print
`oat`. Alunan would need a separate rule excluding writes.

## What we still need to measure

I found no comparable compile times for this search across these models.
Lexical scopes give the checker explicit end points, but branches and
early returns still require analysis. Compare implementations on the same
functions before assuming a simpler rule buys faster builds. Include one
long search loop with many exits as well as many short helpers.

For Alunan, measure bytes copied separately from allocation requests.
Copying `ark` into existing scratch space before a refill moves three
bytes and makes zero requests. Growing that space requires an explicit
allocator and [`Alloc`](../adr/0004-allocation.md), even in an arena.

In the pilot's eight-byte read test, `a` and `rk` arrive in different
reads. Once the refill overwrites `a`, no slice of that buffer contains
the match. Even a matcher that recognizes fragments must leave the
printer a way to recover the whole line.
