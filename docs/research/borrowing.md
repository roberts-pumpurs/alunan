# What does a lifetime annotation buy Alunan?

Can grep overwrite the search pattern before it prints a matching slice?
Can it refill the input buffer? A reader should be able to answer both
questions from the signature of `find`.

I recommend starting with Rust's shared and exclusive borrows. Name the
lifetime of a returned view when there are several possible inputs. Omit
it for one unambiguous input. Infer when a local borrow ends from its last
use on each path. [ADR 0012](../adr/0012-ownership.md) records the decision.

Start with one owner per buffer. A move transfers responsibility for
releasing it. Allow many readers or one exclusive writer. We considered
[Rust's scope-based cleanup](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html)
and chose [explicit cleanup](../adr/0014-explicit-cleanup.md) so readers
can find releases in source. Releasing a buffer and ending a borrow are separate events.
Grep can reuse a buffer many times before it releases the storage.

## One signature changes which edits compile

Here is the Rust example used in the [compiler experiment](borrow_check.py).

```rust
fn find<'buf>(buf: &'buf [u8], pattern: &[u8]) -> Option<&'buf [u8]> {
    if pattern.is_empty() { return None }
    buf.windows(pattern.len()).find(|part| *part == pattern)
}
```

Search for `fn find`. The two occurrences of `&'buf` connect the lifetime
of a successful result to the borrow of `buf`. The caller can reuse
`pattern` immediately. The name describes how long the view stays valid.
It cannot prove which bytes the implementation selected. For instance,
a reference to static data could also live long enough.

```rust
let mut buf = *b"bark";
let mut pattern = *b"ark";
let hit = find(&buf, &pattern).unwrap();
pattern.fill(0);
assert_eq!(hit, b"ark");
buf.fill(0);
```

I compiled four variants. The compiler checked the examples without
executing them.

| Change | Rust compiler result | What the reader learns |
| --- | --- | --- |
| Use the code above | Accepted | Reuse the pattern immediately and the buffer after the last use of `hit`. |
| Overwrite `buf` before the assertion | Rejected, E0502 | The later read of `hit` keeps the borrow active. |
| Give `pattern` the same `'buf` lifetime | Rejected, E0502 | The revised signature makes the caller keep both inputs borrowed, even with an unchanged body. |
| Remove all lifetime names from `find` | Rejected, E0106 | Two input references leave the output lifetime ambiguous. |

This third case is a useful test for an agent. Adding the same lifetime
everywhere can make a definition compile while breaking its callers.
Test an edit that immediately reuses the independent input.

## What the compiler has to do

[Rust's elision rules](https://doc.rust-lang.org/reference/lifetime-elision.html)
give each unnamed input reference a distinct lifetime. One input lifetime
can supply the output lifetime. Methods also have a receiver rule. The
compiler can apply those rules by reading the signature alone. For Alunan
I would start with the one-input rule and require a name for multiple
borrowed inputs, including methods.

The harder work happens inside the function. [Rust's borrow checker](https://rustc-dev-guide.rust-lang.org/borrow-check.html)
tracks moves, computes where references must remain valid in the control
flow graph and checks accesses against active borrows. The last-use rule
lets the example refill the buffer in the same block as the assertion.
A lexical rule that held the borrow until the closing brace would require
an extra block. Naming the lifetime in the signature does not remove that
analysis.

A compiler that inferred an exported borrowing relationship by reading
a function body would have to expose that result to callers. A body edit
could then change the contract invisibly. For Alunan, keeping the
relationship in the signature also gives the [incremental checker](../adr/0002-definition-identity.md)
a concrete input to compare after an edit.

## What a borrow checker cannot prove alone

A slice can refer to live storage and still receive an invalid index.
[Rust's slice API](https://doc.rust-lang.org/core/primitive.slice.html#method.get)
supports a checked lookup that returns `None` on a miss. For Alunan, I
recommend checking lifetimes and conflicting access statically and allowing
a checked lookup when a byte offset comes from input. Proving every offset
at compile time would require stricter rules for indexing.

The compiler also needs sound implementations of allocation, buffer growth
and any foreign calls. [RustBelt](https://plv.mpi-sws.org/rustbelt/popl18/)
proved safety for a subset of Rust and describes separate obligations for
libraries using unsafe operations. None of the example programs here prove
that a new language or its libraries are sound.

## A local timing experiment

Run `python3 docs/research/borrow_check.py` with Rust nightly 2026-11-25
installed through rustup. The run below used an Apple M4 Pro, macOS arm64
and rustc 1.102.0-nightly at commit `739adecd4`.

Each library contained 1,000 copies of a function returning
`buf.get(..end)`, with distinct names. Only one input was a reference.
One variant wrote `'buf` on the input and result, the other omitted it.
Each variant had one warmup and 12 measured runs in alternating order.
The compiler used one frontend thread and emitted metadata only.

| Rustc phase | Omitted lifetime | Named lifetime |
| --- | --- | --- |
| Total, median in milliseconds | 56.15 | 56.94 |
| Total, middle 50% | 56.06 to 56.43 | 56.63 to 57.51 |
| MIR checking, median in milliseconds | 17.52 | 17.61 |
| MIR checking, middle 50% | 17.47 to 17.62 | 17.53 to 17.77 |

The median totals differed by 0.79 ms for 1,000 functions. I would choose
the spelling for readability. [This compiler's MIR checking phase](https://github.com/rust-lang/rust/blob/739adecd444342128b4ef32cbbd8352856cb1651/compiler/rustc_interface/src/passes.rs#L1191-L1212)
includes borrow checking, liveness and other checks. These numbers cannot
isolate the cost of borrowing. They say little about large functions,
incremental builds or code generation. They give no speed ranking for
[other ownership models](ownership-alternatives.md).

## What to try before choosing the syntax

A candidate spelling could name the input directly.

```text
fn find(buf: &Bytes, pattern: &Bytes) -> Option<&Bytes> from buf
```

Here `from buf` would express the same lifetime dependency as `'buf`.
[Swift's lifetime dependency experiments](https://forums.swift.org/t/pitch-3-compile-time-lifetime-dependency-annotations/84968)
explore naming parameters. A parameter name reads well in this example.
Named lifetimes can also describe a stored view in a type declaration
where there is no function parameter to name. I would keep one notation
until testing a stored view and a function that can return either input.

For the next experiment, give agents both signatures and ask them to
change the pattern and refill the buffer at the earliest safe points.
Count correct first edits, unnecessary copies and added allocations.
Ask each agent to locate the borrow, the conflicting write and the later
use before showing compiler output. [Crichton, Gray and Krishnamurthi](https://arxiv.org/abs/2309.04134)
found that Rust learners struggled to connect compiler rejections to
runtime consequences. Their study concerned humans. We still need to
measure how agents perform on these edits.
