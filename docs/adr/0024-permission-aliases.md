# 0024. Name field permissions and the lifetime of a returned match

Status: Accepted

## Context

Can grep change its pattern before printing a match? Search for
`from state.buffer` to find results that keep the buffer borrowed. Follow
`type ScanAccess` to find every field the scanner can read or mutate.
Then find the last use of the match to see when grep can refill the buffer.

## Decision

Give a repeated [field list](0023-mixed-field-borrows.md) a name. Start
with aliases in parameter and receiver declarations. Each use expands
to the same permission list with fresh, independent input lifetimes.

```text
type ScanAccess = SearchState only {
    &pattern,
    &buffer,
    &mut count,
}

fn scanLine(state: ScanAccess) -> Unit

impl SearchState {
    fn scanLine(self: ScanAccess) -> Unit
}
```

The two declarations show the same contract. A caller still writes
`scanLine(&mut state)` or `state.scanLine()`. A [remainder](0021-typed-remainders.md)
without `file` still qualifies. The alias creates no owner and grants
no access to unlisted fields.

Use aliases when several functions need the same permissions. Keep a
one-off list inline. Each alias saves repetition but adds a lookup.
When a change adds `&mut pattern` in place of `&pattern`, search for
`ScanAccess` to review every function that gains permission to write.

## A match that borrows the buffer

Suppose `scan` increments the count on a match and returns the matching
bytes. One parameter contains three borrows. Apply the
[existing lifetime rule](0012-ownership.md) to the individual borrows.
Write `from` on the returned reference to name its dependency.

```text
fn scan(state: ScanAccess) -> Option<&[u8] from state.buffer>
```

Expand the alias and check the same lifetime constraints as this
declaration with a named lifetime.

```text
fn scan<'buf>(
    state: SearchState only { &pattern, &'buf buffer, &mut count }
) -> Option<&'buf [u8]>
```

The two occurrences of `'buf` connect the lifetime of the result to
the buffer borrow. The signature leaves the pattern and count available
after the call. The compiler must reject a body that returns a slice of
the independently borrowed pattern.

```text
let hit = scan(&mut state)
state.pattern.clear()
state.count = 0
inspect(move hit)
state.buffer.clear()
```

Moving the buffer clear before `inspect` would invalidate a possible
match. Reject that edit. If the caller only needs a count, returning an
integer avoids keeping any borrow alive through the result.

## When to name a dependency

Infer the output lifetime when there is one unambiguous borrowed input.
Otherwise require the signature to declare the relationship. Count
borrows after expanding aliases. The compiler checks the body against
that signature. It never infers a public contract from the implementation.

```text
fn first(buffer: &[u8]) -> Option<&u8>
fn find(buffer: &[u8], pattern: &[u8]) -> Option<&[u8] from buffer>
fn longest(a: &String, b: &String) -> &String from { a, b }
```

For `longest`, either input can supply the result. The caller must keep
both borrows valid through the result's last use. The equivalent named
signature is `fn longest<'a>(a: &'a String, b: &'a String) -> &'a String`.

A dependency states how long the returned reference must remain valid.
It cannot prove which bytes the function selected. A reference to static
storage can satisfy the same lifetime constraint.

## Stored references

Keep named lifetimes for stored references, generic types and callbacks.
When a field already holds a reference and the dependency is ambiguous,
require a named lifetime. For example, a window can go out of scope
while the original input remains live.

```text
struct Window<'data> { bytes: &'data [u8] }

impl<'data> Window<'data> {
    fn bytes(&self) -> &'data [u8] {
        self.bytes
    }
}
```

Here the result shares the lifetime of the stored reference. Tying the
result to the temporary borrow of `self` would prevent the caller from
using it after the window goes away.

## Alternatives

We considered writing `ScanAccess<buffer: 'buf>` on the parameter and
`&'buf` on the result. With `from state.buffer`, the reader can find
the dependency in one search. The
[lifetime syntax research](../research/lifetime-syntax.md) compares both
spellings and tests the window example.

A single shared lifetime for all three fields would also be safe.
It would prevent the caller from changing the pattern or resetting
the count while using the match.

## Checks for the prototype

I tested the underlying lifetime rules with this Rust 1.96.1 equivalent.
It uses a tuple of references in place of Alunan's field selection.

```rust
type ScanAccess<'p, 'b, 'c> = (&'p [u8], &'b [u8], &'c mut usize);

fn scan<'buf>((pat, buf, count): ScanAccess<'_, 'buf, '_>) -> Option<&'buf [u8]> {
    if pat.is_empty() { return None }
    let hit = buf.windows(pat.len()).find(|part| *part == pat)?;
    *count += 1;
    Some(hit)
}
```

For input `bark` and pattern `ark`, Rust accepted changing the pattern
and assigning to the count before checking that the match was `ark`.
It rejected overwriting the input before that check with E0502.
Changing only the parameter to `ScanAccess<'buf, 'buf, 'buf>` made the
pattern edit fail with E0502 and the count assignment fail with E0506.

Run the same cases in Alunan. Also check these boundaries.

1. Reject a bare borrowed result for `scan` even though the alias appears
   as one parameter. Reject `from state` as ambiguous and `from state.file`
   because the alias grants no access to the file.
2. Keep the result of `longest` live. Reject releasing either input
   before the result's last use. Repeat with the named lifetime spelling.
3. Accept using the result of `Window.bytes` after the window goes away
   if the input remains live. Reject releasing the input first.

Storing permission sets as values and returning them from functions
remain open.

## Compiler coverage

In [the scanner](../../tests/programs/permission-aliases.alu), search
for `from state.buffer`. The pattern and the line use separate ranges
of one array. After the call, writing the first pattern byte is legal.
Writing the last line byte before printing fails. The compiler tracks
the field through the alias, the split and the method call. Changing
[the body](../../tests/programs/permission-wrong-source.alu) to return
the other field fails even when both fields have the same type.

A shared list that names every field still introduces one borrow per
field. Ordinary `&self` introduces one borrow of the whole receiver.
The compiler checks both forms before emitting code. The lifetime
declaration adds no runtime parameter.

Run `cargo test --locked permission_aliases` for direct calls, methods,
[generic effects](../../tests/programs/permission-effect.alu), wrong
sources and signature edits. [Mixed aliases](../../tests/programs/mixed-fields.alu) can update
a counter while returning a view. A returned view can also [borrow an owned field](0023-mixed-field-borrows.md#views-of-owned-fields). A call returning a
struct of views still keeps every declared source live for each view.

[Two sources](../../tests/programs/permission-ranges.alu) can share
one array. If a call returns bytes 0 or 2, the caller can still write
byte 1. Merging both ranges by owner alone rejected that write. The
loan checker now keeps the instruction that created each range in the
loan key. A repeated visit to one instruction in a loop can still merge
its ranges. The key exists only during checking.

## Named input lifetimes

In [the named scanner](../../tests/programs/named-lifetimes.alu),
search for `'buf` in the signature of `scan`. Only the buffer supplies
that lifetime. The count can change and the caller can reuse the
pattern bytes before printing. Adding `'buf` to the pattern borrow
makes that same write fail. In `longest`, both inputs share `'a`.
The caller must protect both, even when it knows which one is longer.

The [resolver](../../src/adr_0024_permission_aliases.rs) translates
each output lifetime to its input names before it checks the body.
Choose either a lifetime name or `from` for one output. An operation
and its handler can use different names when they select the same
inputs. An [unlisted field](../../tests/programs/named-lifetime-wrong.alu)
fails at the return expression.

Run `cargo test --locked named_lifetimes`. The two spellings of the
scanner emit identical C. The incremental test adds the second source
and compares the error against a clean check.

## Stored lifetime checks

The [window program](../../tests/programs/window.alu) has two inputs.
Search for `Window<'line, 'k>`. The first argument supplies the
lifetime of `bytes`, even though the implementation declares `'k`
first. The method returns a view tied to `'line`. After the block
ends, the program can overwrite `prefix` before printing. Writing to
`line` at that point fails. Returning [a view of a local array](../../tests/programs/window-escape.alu)
fails at the method call.

The [resolver](../../src/adr_0024_permission_aliases/stored.rs) expands
`&self` to a list of all fields with their stored lifetime names.
The backend still passes one pointer. Adding the same lifetime to
a second field keeps both sources live at the caller. Run
`cargo test --locked stored_lifetimes` to compare clean and cached
checks, including a change to the lifetime of the key.

[The parameter example](../../tests/programs/window-parameter.alu)
passes `&mut Window<'text, 'key>` to `scan`. It updates the count
and calls a helper whose callback takes `&Window<'x, 'y>`. The
callback returns `&'x [u8]`. Follow the first argument of each
`Window` to see why the caller can still change the key.

Run `cargo test --locked window_parameters`. Swapping the two
[argument positions](../../tests/programs/window-parameter-wrong.alu)
changes which field can supply the result. Swapping the callback's
return lifetime makes the diagnostic name both fields. The
[operation example](../../tests/programs/window-operation.alu)
checks the same contract across an effect and its handler.

## Stored input beside owned storage

In [the allocation example](../../tests/programs/stored-allocator.alu),
`State<'input, A>` borrows the input and owns a buffer and a string.
Search for `'input` to find the stored view. Search for `A` in the
field declarations to find both owners. As on a function, write
the lifetimes before the allocator identity. A reader can follow
`'line` in `save` to see why the caller can still read the original
bytes after releasing both allocations.

[Returning the buffer's bytes](../../tests/programs/stored-allocator-wrong.alu)
under that lifetime would allow a read after release. The checker
rejects the return. An earlier check also rejected appending the
external input to the buffer. It compared the struct alone and missed
that the borrow came from a different field. The checker now compares
the field as well.

Run `cargo test --locked stored_allocator` for 24 combinations of
source, destination and operation. The tests also fail each request,
check both releases and compare the C after renaming both parameters.

## Taking the struct by value

Search [the callback example](../../tests/programs/window-value.alu)
for `move window`. Each call transfers the whole struct. Its two views
still point into the caller's arrays. The type `Window<'line, 'k>`
and the result `&'line [u8]` make the caller protect just the first
array. The same contract can use `Bytes from view.bytes`. A bare
`Bytes` would leave two possible sources. Repeating the same lifetime
for both fields keeps both arrays borrowed.

In [the consuming helper](../../tests/programs/window-consume.alu),
`Line<'a, P>` also owns a buffer. The helper frees that buffer and
returns the original input. Returning the buffer's bytes would leave a
dangling view. The compiler rejects that return even when the caller
and callee use the same allocator.

Run `cargo test --locked window_value`. The tests check callback
signatures, reject [the wrong field](../../tests/programs/window-value-wrong.alu)
and compare clean and cached output. Failing the nine-byte allocation
leaves the returned view intact and requires no release. When it
succeeds the helper releases the nine bytes once.

## Callback lifetimes

In [the forwarding program](../../tests/programs/callback-lifetimes.alu),
`fn<'line>(&'line [u8], Bytes) -> &'line [u8]` ties the result to
argument 1. The lifetime belongs to the callback. Each invocation
can borrow different storage. Search for `forward(` and follow the
arguments in order. The second call swaps the inputs. The caller
can overwrite the key after printing the second result while the
first result remains live.

The binder follows the same spelling as a function declaration.
Declaring the lifetime on the enclosing helper would leave its
meaning unclear when that helper calls the callback twice. Use a
fresh binder on the callback. The compiler compares input positions
and field names after resolving the signatures. Changing the name
alone leaves generated C unchanged.

Run `cargo test --locked callback_lifetimes`. The [wrong callback](../../tests/programs/callback-lifetime-wrong.alu)
returns argument 2. The diagnostic points to both signatures. The
tests also forward a callback under a different lifetime name.
