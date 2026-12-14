# 0024. Name field permissions and the lifetime of a returned match

Status: Proposed

## Context

Can grep change its pattern before printing a match? Search for
`fn scan` to see which borrow must survive the call. Follow
`type ScanAccess` to find every field the scanner can read or mutate.
Then find the last use of the match to see when grep can refill the buffer.

## Proposal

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
Try naming the field at the use of the alias.

```text
fn scan<'buf>(state: ScanAccess<buffer: 'buf>) -> Option<&'buf [u8]>
```

Here is the same declaration after expanding the alias.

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

## Alternatives

Put the dependency directly on the result.

```text
fn scan(state: ScanAccess) -> Option<&[u8] from state.buffer>
```

In this candidate, `from state.buffer` denotes the same lifetime link
as `buffer: 'buf` and `&'buf` above. A reader can search for the field
in the return type. The [lifetime syntax research](../research/lifetime-syntax.md)
shows why a field that already holds a reference needs more care.

A Rust-style positional alias could put the lifetime on the definition.

```text
type ScanAccess<'buf> = SearchState only {
    &pattern,
    &'buf buffer,
    &mut count,
}

fn scan<'buf>(state: ScanAccess<'buf>) -> Option<&'buf [u8]>
```

This uses familiar generic syntax. Readers must follow the alias to
learn which field carries `'buf`. The proposed `buffer: 'buf` spelling
adds syntax but answers that question at the function signature.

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

Run the same cases in Alunan. Reject a missing lifetime link for a
borrowed result with multiple possible inputs, even when the alias
appears as one parameter. Reject a link to an absent field. Storing
permission sets as values and returning them from functions remain open.
