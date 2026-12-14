# Which field must stay borrowed after a call?

Grep searches `bark` for `ark`. Can it clear the pattern, reset the
count and still print a borrowed match? Both spellings below can say
yes. [ADR 0024](../adr/0024-permission-aliases.md) adopts C for direct
dependencies and keeps named lifetimes for more complex cases.

```text
// B
fn scan<'buf>(state: ScanAccess<buffer: 'buf>) -> Option<&'buf [u8]>

// C
fn scan(state: ScanAccess) -> Option<&[u8] from state.buffer>
```

Search for `from state.buffer`
to find this dependency in one place. With B, find the lifetime in the
return type and match it to a field on the input. In either version,
read `type ScanAccess` to see which fields the call itself can mutate.

## What goes wrong in Rust?

[Zhu and colleagues](https://songlh.github.io/paper/survey.pdf#page=5)
examined 100 Rust questions on Stack Overflow. They found 30 violations
involving lifetime reasoning across function boundaries. In eight cases
a call kept a borrow active longer than the programmer expected.
The study did not compare these two syntaxes or measure agent performance.

Suppose a matcher searches a caller's buffer. Under Rust's
[elision rules](https://doc.rust-lang.org/reference/lifetime-elision.html),
`fn find(&self, buf: &[u8]) -> &[u8]` ties the result to `self`.
Returning `&buf[1..]` fails even if the body never reads `self`.
To return a slice of the buffer, write
`fn find<'b>(&self, buf: &'b [u8]) -> &'b [u8]`.

The [language team's 2017 notes](https://internals.rust-lang.org/t/lang-team-minutes-elision-2-0/5182)
describe what happens when you discover the problem while writing
the return type. You have to go back and edit both the generic
parameter list and the type of `buf`. The team considered letting
you write `-> &'buf [u8]` instead. The parameter name would stand
for the single elided lifetime in its type.

[RFC 2115](https://rust-lang.github.io/rfcs/2115-argument-lifetimes.html#possible-extension-or-alternative-backreferences)
records why the authors dropped that shorthand. Mixing it with implicit
lifetime declarations made readers check both parameter names and
lifetime names to resolve `'buf`. And which argument should name the
lifetime in `fn pick<'a>(x: &'a str, y: &'a str) -> &'a str`?
Either input can supply the result. The caller must keep both borrows
valid through the last use of the result.

Elision can also hide the borrow itself. In
`fn items(scores: &[u8]) -> std::slice::Iter<u8>`, a reader has to
look up `Iter` to see that it borrows. [Rust 1.89](https://blog.rust-lang.org/2025/08/07/Rust-1.89.0/#mismatched-lifetime-syntaxes-lint)
started warning here and suggesting `Iter<'_, u8>`. An earlier lint
also flagged `&mut fmt::Formatter` in `Display::fmt`, where the hidden
lifetime tells the caller nothing about the result.

### One argument can contain several borrows

Rust lets a caller [borrow fields separately](https://doc.rust-lang.org/reference/expressions/field-expr.html#borrowing).
While draining `self.messages`, a loop can increment a counter in
`self.statistics`. Extract that increment into a method taking
`&mut self` and the call conflicts with the drain. Niko Matsakis's
[view types proposal](https://smallcultfollowing.com/babysteps/blog/2026/03/21/view-types-max-min/)
would let the helper declare `&mut self {statistics}`.

In [Alunan's scan example](../adr/0024-permission-aliases.md),
searching for `type ScanAccess` reveals three independent borrows.
The 2017 shorthand cannot say which one survives the call.
Matsakis's [proposal for place-based syntax](https://smallcultfollowing.com/babysteps/blog/2024/06/02/the-borrow-checker-within/)
would let a programmer name a field such as `'self.model` or several
possible sources such as `'(x.y, z)`. Applied to `scan`, that would
put `'state.buffer` in the result. Option B puts `buffer: 'buf` on
the parameter and repeats `'buf` in the result. Either spelling lets
a reader searching for `fn scan` see that the caller can reset
`count` before printing the match.

The [Rust project roadmap](https://goals.rust-lang.org/2026/roadmap-borrow-checker-within.html)
lists place-based lifetime syntax as future work. The separate view
types experiment concerns which fields a call accesses. A method could
read both `pattern` and `buffer` but keep only `buffer` borrowed afterward.

## How other languages express the dependency

[Mojo](https://mojolang.org/docs/manual/values/lifetimes/) lets a return
type name an input expression. Its manual uses `ref[self.names[0]] String`
and `ref[a, b] String`. In the second example either string can supply
the result, so both must stay alive. This gives Alunan a concrete test
for `from { a, b }`. The spelling alone tells us nothing about whether
Mojo tracks independently mutable siblings like Alunan's `count`.

[D](https://dlang.org/spec/function.html#return-scope-parameters)
puts the information on the input. For a pointer parameter, `return scope`
allows the pointer to escape through the result, while `scope` alone
prevents that escape. This shows how an input declaration can answer
a caller's question without inventing a lifetime name. One annotation
on a three-field alias would still leave the field ambiguous.

[Swift's experimental design](https://raw.githubusercontent.com/swiftlang/swift-evolution/refs/pull/2750/head/proposals/NNNN-lifetime-dependency.md)
distinguishes borrowing a value from inheriting a dependency it already
carries. Its `borrow` example creates a span over an array. Its `copy`
example passes on the span's existing dependency. The
[Swift pitch](https://forums.swift.org/t/pitch-2-lifetime-dependencies-for-non-escapable-values/78821)
describes the feature as experimental. This distinction also explains
the [objection in RFC 2115](https://rust-lang.github.io/rfcs/2115-argument-lifetimes.html#possible-extension-or-alternative-backreferences)
that naming an argument can obscure a borrow inside it.

## A wrapper can disappear before its contents

I compiled and ran this example with Rust 1.96.1.

```rust
struct Window<'data> { bytes: &'data [u8] }

impl<'data> Window<'data> {
    fn bytes(&self) -> &'data [u8] { self.bytes }
}

fn main() {
    let input = *b"bark";
    let hit;
    {
        let w = Window { bytes: &input[1..] };
        hit = w.bytes();
    }
    assert_eq!(hit, b"ark");
}
```

The bytes live in `input`, so the assertion succeeds after `w` leaves
scope. Changing just the return type to `&[u8]` ties the result to
`&self` under Rust's receiver rule. Rust rejects the same caller with
E0597 because `w` is gone by the assertion.

I also compiled the [scanner experiment](../adr/0024-permission-aliases.md#checks-for-the-prototype).
Returning the independently borrowed pattern failed with E0621.
Returning the literal `b"ark"` succeeded. Rust lets a
[longer-lived reference satisfy a shorter lifetime](https://doc.rust-lang.org/reference/subtyping.html).
Even an explicit lifetime link does not prove that the bytes came
from the buffer. A test that checks only `ark` would miss a hardcoded
result. Vary the input and pattern when testing the scanner.

## What to prototype

1. Give each borrowed field its own lifetime. Expand `from state.buffer`
   to B's lifetime relationship before checking the body. Reject a field
   absent from the alias. Reject an ambiguous `from state`.
2. Keep named lifetimes for a stored borrow such as `Window<'data>`.
   Reject ambiguous shorthand if a field is itself a reference.
3. For a result that can depend on either input, try `from { a, b }`.
   Check that neither owner can release its storage before the result's
   last use.
4. Give readers and agents just the B or C signature. Ask which fields
   they can overwrite before printing, then repeat with the wrapper.
   Record wrong answers and declarations opened. This would test the
   [source readability goal](../adr/0008-source-readability.md) directly.
