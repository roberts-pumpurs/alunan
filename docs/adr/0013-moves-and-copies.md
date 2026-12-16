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

## Which types allow `copy`?

User-defined types are move-only by default. To allow explicit copies,
the author declares `implements Copy` on the type. The compiler rejects
the declaration if any field cannot be copied.

```text
struct LineNumber implements Copy {
    value: u32,
}

struct OwnedFd {
    value: u32,
}
```

Can grep save a second copy of a line number or a file descriptor? Search
for `implements Copy` to find the types that opt in. Both structs contain
one integer. A line number can appear in several reports. An `OwnedFd`
represents responsibility for closing a file. Copying the integer would
give two owners the same descriptor.

The author has to write `implements Copy` even for a one-field struct.
In exchange, the reader can tell whether `copy number` is legal from the
declaration alone. A bare `let saved = number` still fails.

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
5. Accept `let saved = copy number` for a `LineNumber`. Reject `copy fd`
   for an `OwnedFd` even though its only field is copyable.
6. Add an `OwnedFd` field to a struct that declares `implements Copy`.
   Reject the declaration and identify the field that prevents copying.

## Moving and copying structs

Run `cargo test --locked nominal_structs`. A
[line number](../../tests/programs/line-number.alu) opts into `Copy`.
Its alias `Line` keeps the same identity through an effect request.
An [offset](../../tests/programs/wrong-line.alu) with an identical field
has its own type. Moving a value on [one branch](../../tests/programs/struct-after-move.alu)
makes a later unconditional field read invalid.

A struct can contain scalars, unions, byte or text views and
[nested structs](0021-typed-remainders.md#nested-structs). Copying a [label](../../tests/programs/struct-view.alu)
copies its text view and keeps the original loan alive through both uses.
Moves and copies preserve [field refinements](0035-library-policies.md#checked-field-values).
A field of type `Buffer<A>` or `String<A>` rules out `implements Copy`.
Use a [split](0021-typed-remainders.md) to move that field out.

## Copies in call arguments

Can the caller change the input after `select(copy saved)`? In
[the label example](../../tests/programs/copy-argument.alu), search for
`copy label` and `saved.count`. Changing the copy's count leaves the
original count intact. Both labels still point into the same array.
Follow `select` to see which bytes it returns. The write to `input[0]`
must come after the last use of those bytes.

Run `cargo test --locked copy_argument`. Both engines print `aa`, `aa`
and `ba` on separate lines. Moving the write above the last use or
moving the label before copying it fails even after a successful check
of the original file. The same copy rule applies to a typed binding,
a function result and an effect argument.

## Forwarding a bound error

Can the same failure fill both fields of `Issue.Both`? Search
[error-move.alu](../../tests/programs/error-move.alu) for
`move e`. In the first branch, `e.incomplete()` inspects the failure
and `let saved = move e` takes it. The other branch pairs the
original error with a second failure. Each field takes one error.

A pattern such as `Err(e)` introduces a binding. Constructing a new
result from that binding requires `Err(move e)`. The checker rejects
[implicit transfer](../../tests/programs/error-move-implicit.alu)
and [two moves of one error](../../tests/programs/error-move-twice.alu).
It also checks reads after a transfer, including `e.offset()`.
A fresh expression such as `Err(Issue.Empty)` needs no move.

The same rule applies to `panic(move e)` and `Raise.raise(move p)`
in [info-redirect.alu](../../tests/programs/info-redirect.alu).
Run `cargo test --locked error_move` for ownership edits and two
different UTF-8 failures in one result.
