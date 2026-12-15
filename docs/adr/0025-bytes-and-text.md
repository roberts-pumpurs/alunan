# 0025. Distinguish borrowed bytes from validated text

Status: Accepted

## Context

Will [grep](../../examples/grep.alu) print a matching line containing
the byte `0xFF`? Search for `type Bytes`, then follow `Input.read`
through `matches` to `Output.line`. None of those operations needs to
decode characters. A reader still needs the [host contracts](../grep.md#provisional-host-and-library-contracts)
to verify that the handlers preserve the bytes.

## Decision

Use `&[u8]` for borrowed bytes. In grep, `Bytes` is a local alias for
that type. Use `b'\n'` for one byte and `b"ark"` for a borrowed byte
literal. Lengths and offsets count bytes.

Use `&str` for borrowed, valid UTF-8. Check text literals like `"ark"`
at compile time. Require an explicit conversion in either direction.
Both operations borrow the original storage.

```text
fn utf8(bytes: &[u8]) -> Result<&str from bytes, Utf8Error>
fn bytes(text: &str) -> &[u8] from text
```

The [return dependency](0024-permission-aliases.md) prevents the owner
from modifying the bytes while the text view is live. Omitting `needs`
rules out allocation. A reader can search for `utf8` to find where a
program pays for validation and can fail. The reverse conversion needs
no scan. Neither conversion replaces bytes or normalizes text.

Report the byte offset where the valid prefix ends. Distinguish invalid
input from an incomplete final sequence. Only the latter can become
valid when the caller appends more bytes. Grep can skip validation
entirely, even when a read splits a character.

## Slicing text

Reject `text[i]` on `&str`. Use `bytes(text)[i]` to read one byte.
Check a half-open range of byte offsets with `sliceText`.

```text
fn sliceText(text: &str, start: usize, end: usize) -> Option<&str from text>
```

Return `None` if the range is reversed, exceeds the byte length or
cuts through a UTF-8 sequence. The library can check both endpoints
without validating the whole string again. A valid cut can still
separate a letter and a combining accent.

The [language comparison](../research/strings-and-bytes.md) shows how
Lean ties a position to one string. With plain integers, a reader
must trace where the offsets came from. A range from another string
can pass both checks and select the wrong text.

## Search results

Prefer a borrowed slice when the caller needs the matching content.
For example, a text search can follow Koka's approach.

```text
fn findText(text: &str, pattern: &str) -> Option<&str from text>
```

The caller can print the match after releasing the pattern. It must
keep the source text alive through the last use of the match. Return
an offset when the caller needs a position. Grep only needs to know
whether a line matched, so `matches` still returns `Bool`.

## Tradeoffs

Requiring text at the input boundary would make grep reject or alter
lines it could otherwise search. A byte-oriented API leaves text users
with an extra conversion to check. [Owned strings](0026-owned-strings.md)
use the same UTF-8 guarantee. Text equality and iteration over user-perceived
characters remain open.

## Checks for the prototype

1. Match `ark` in `b"ark\xFF\n"` and print every byte unchanged.
   Reject the same byte sequence in `utf8` at offset 3.
2. Validate `b"caf\xC3\xA9"` without allocating. The input has five
   bytes. Reject a refill while the caller still uses the text view.
3. Split the two bytes of the last character across reads. Grep must
   preserve both bytes even though neither fragment is valid UTF-8 alone.
   Check that `utf8` reports an incomplete sequence at offset 3 for
   `b"caf\xC3"` and invalid input at offset 0 for `b"\xA9"`.
4. On `"café"`, accept `3..5` as `"é"` and `5..5` as empty. Return
   `None` for `0..4`, `4..5`, `5..3` and `0..6`.
5. Search for `b"\xC3\xA9"`. Match the line ending in those two bytes
   and skip the line ending in `b"e\xCC\x81"`.
6. Reject `text[3]` for `text: &str`. For `"café"`, check that
   `bytes(text)[3]` yields `0xC3` without allocating.
7. Find a match in a buffer with a separately owned pattern. Accept
   releasing the pattern before printing the match. Reject refilling
   the buffer before that same print.

## Literal checks

```sh
rg -n 'bytes\(|&str|from text' tests/programs/text-literal.alu
target/debug/alunan dump-ir tests/programs/text-literal.alu
cargo test --locked utf8_views
```

The [literal example](../../tests/programs/text-literal.alu) prints
composed and decomposed accents, a NUL and an empty line. The compiler
validates each text literal after decoding escapes. A pair of escapes
such as `"\xC3\xA9"` forms one valid character. A lone `"\xC3"` fails
at the literal. Byte literals still accept arbitrary byte values.

The graph distinguishes `&str` and `Bytes`. Both have the same native
pointer and length. `bytes(text)` preserves the loan and byte length
without scanning the text. A direct [text index](../../tests/programs/text-index.alu)
reports how to request a byte instead.
