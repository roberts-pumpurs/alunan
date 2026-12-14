# When should grep treat bytes as text?

Follow `search` in [grep](../../examples/grep.alu). With the pattern
`ark` and input `b"ark\xFF\n"`, `matches` finds `ark` at offset 0.
`Output.line` writes all four bytes, including `0xFF` at offset 3,
then adds the line feed. Grep can do all of this without decoding the line.

Now search for the UTF-8 bytes of `é`. The first read returns
`b"caf\xC3"` and the next returns `b"\xA9\n"`. Grep saves the first
four bytes in `pending` before reusing the input buffer. It appends
`0xA9`, matches `C3 A9` at offset 3 and prints `b"caf\xC3\xA9\n"`.

Requiring each read to be valid UTF-8 would reject both inputs.
Checking whole lines would still reject the first. The
[pilot](../grep.md) needs neither check. A caller that wants Unicode text needs to know which failure
another read can fix.

## What can a type tell us about a position?

In `café`, byte offset 4 lands inside `é`. The same offset in `cafe`
marks the end of the string. A type called `ByteOffset` can tell us
the unit. It cannot tell us which string we measured.

[Lean](https://lean-lang.org/doc/reference/latest/Basic-Types/Strings/)
makes that distinction explicit. `String.Pos.Raw` holds a byte offset.
`String.Pos s` pairs it with a proof that the offset is valid for
the particular string `s`. A checked conversion can return `none`.
Once it succeeds, a function that takes `String.Pos s` can rely on
the boundary. A position at the end is valid for slicing. Reading
a character there requires a separate check.

Lean's type names the string whose boundaries the proof covers.
Two strings can have the same lifetime and different
boundaries. Our [borrow dependencies](../adr/0024-permission-aliases.md)
alone cannot express Lean's guarantee.

[Koka's `find`](https://koka-lang.github.io/koka/doc/std_core_sslice.html)
returns `maybe<sslice>`. A successful match carries the source string
and the range. Calling `string` on the slice creates a fresh substring.
The caller can use the match directly. Returning two offsets instead
would leave the caller responsible for choosing the right string.

Alunan can get that benefit with a borrowed result.

```text
fn findText(text: &str, pattern: &str) -> Option<&str from text>
```

The caller can print the match directly. A caller that needs the
column number still needs a position and a unit. The pilot only asks
whether the line matched, so its `matches` can keep returning `Bool`.

## What does a literal promise?

[Unison](https://www.unison-lang.org/docs/language-reference/built-in-types/)
separates `Bytes` and Unicode `Text`. Its
[byte literals](https://www.unison-lang.org/docs/language-reference/literals/)
spell the bytes of `ark` as `0xs 61726b`. The
[Austral specification](https://austral-lang.org/spec/spec.html#expr-str)
gives string constants the type `FixedArray[Nat8]`. A function that
accepts such an array needs another way to establish UTF-8 validity.

For Alunan, `b"ark"` keeps the search term readable and identifies
a byte literal. Reserve `"ark"` for validated text. A search for
`ark` then finds both spellings. Hex escapes still require the reader
to recognize the bytes.

## Where do Zig and Go decode the bytes?

### Zig

Zig 0.15.2 uses [`[]const u8` for strings](https://ziglang.org/documentation/0.15.2/#Slices).
The slice can contain [invalid UTF-8](https://ziglang.org/documentation/0.15.2/#String-Literals-and-Unicode-Code-Point-Literals).
[`std.unicode.Utf8View.init`](https://github.com/ziglang/zig/blob/0.15.2/lib/std/unicode.zig#L358-L371)
returns `error.InvalidUtf8` for the line containing `0xFF` and for each
fragment of `café` taken separately. For the complete line, it
returns a view of the same bytes without allocating.

A Zig port can grow `pending` with [`try pending.appendSlice(alloc, part)`](https://github.com/ziglang/zig/blob/0.15.2/lib/std/array_list.zig#L971-L977).
The caller supplies the allocator and propagates allocation failure.

[small-angel reported](https://github.com/ziglang/zig/issues/18694)
that a development build of Zig failed on Windows when it tried to
convert an environment variable with an unpaired UTF-16 surrogate to UTF-8.
Alunan's host will need a separate rule for converting Windows arguments
to the byte slices in `argv`.

### Go

Go's [immutable `string` holds arbitrary bytes](https://go.dev/blog/strings).
[`string(line)`](https://go.dev/ref/spec#Conversions_to_and_from_a_string_type)
preserves `0xFF` and [can allocate a copy](https://go.dev/src/runtime/string.go#L134).
Call [`utf8.Valid(line)`](https://pkg.go.dev/unicode/utf8#Valid) if the
consumer requires UTF-8.
A [`range` loop](https://go.dev/ref/spec#For_statements) over `[]byte`
yields bytes. Over a string it yields `U+FFFD` for `0xFF`. Decoding
each read separately yields two replacement characters for `é`.
Writing those characters loses the original bytes.
[MaramHarsha reported](https://github.com/cli/cli/issues/14216) that
`gh gist create` exited successfully after Go's JSON encoder replaced
each Latin-1 `E9` with `EF BF BD`.

[`pending = append(pending, part...)`](https://go.dev/ref/spec#Appending_and_copying_slices)
allocates a new array when the new length exceeds capacity. The call takes
no allocator and returns no allocation error.

## What does validation cost in Rust?

[Rust's `str::from_utf8`](https://doc.rust-lang.org/std/str/fn.from_utf8.html)
checks the bytes and borrows the same storage. A long valid line
requires a scan even when the allocator sees no requests.
[`Utf8Error`](https://doc.rust-lang.org/std/str/struct.Utf8Error.html#method.error_len)
reports the length of the valid prefix. A missing error length means
the input ended mid-sequence. Save the suffix and retry with more input.
At end of file the incomplete sequence is an error.

For owned storage, [`String::from_utf8`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8)
can reuse a vector. On failure,
[`into_bytes`](https://doc.rust-lang.org/std/string/struct.FromUtf8Error.html#method.into_bytes)
returns it. If Alunan adopts this operation, both paths must identify
who owns the buffer and who must release it. Grep can search the
borrowed bytes directly.

## Do two spellings of café match?

The first spelling ends with `U+00E9`. The second ends with `U+0065`
and a combining accent, `U+0301`. Rust compares the strings as unequal.
[Swift](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/stringsandcharacters/)
treats them as equal under Unicode canonical equivalence. Swift counts
four extended grapheme clusters in each. A cluster groups the parts
a reader typically perceives as one character.

I ran these examples with Rust 1.96.1 and Swift 6.4.2.
Rust's [`get`](https://doc.rust-lang.org/std/primitive.str.html#method.get)
also checks that a byte range cuts the string at valid boundaries.

```rust
use std::str;

fn main() {
    let a = "caf\u{e9}";
    let b = "cafe\u{301}";
    assert_ne!(a, b);
    assert_eq!((a.len(), b.len()), (5, 6));
    assert_eq!((a.chars().count(), b.chars().count()), (4, 5));
    assert_eq!(a.get(..4), None);
    assert_eq!(a.get(3..5), Some("é"));

    let bytes = a.as_bytes();
    let text = str::from_utf8(bytes).unwrap();
    assert_eq!(text.as_ptr(), bytes.as_ptr());
    let split = str::from_utf8(&bytes[..4]).unwrap_err();
    assert_eq!((split.valid_up_to(), split.error_len()), (3, None));

    let line = b"ark\xFF\n".to_vec();
    let address = line.as_ptr();
    let failure = String::from_utf8(line).unwrap_err();
    let bad = failure.utf8_error();
    assert_eq!((bad.valid_up_to(), bad.error_len()), (3, Some(1)));
    let recovered = failure.into_bytes();
    assert_eq!(recovered.as_ptr(), address);
    assert_eq!(recovered, b"ark\xFF\n");
}
```

```swift
let a = "caf\u{e9}"
let b = "cafe\u{301}"
precondition(a == b)
precondition(!a.utf8.elementsEqual(b.utf8))
precondition(a.count == 4 && b.count == 4)
precondition(a.unicodeScalars.count == 4 && b.unicodeScalars.count == 5)
```

To reproduce the pilot's choice, pipe both lines into ripgrep.

```sh
printf 'caf\303\251\ncafe\314\201\n' | rg --no-config --color never -a -F 'é' - | od -An -tx1
```

Only the first line matched, with output bytes `63 61 66 c3 a9 0a`.
Validating both lines would leave their bytes different. Matching both
would require a separate rule for equivalent spellings.
[ADR 0025](../adr/0025-bytes-and-text.md) proposes how to make validation
visible in Alunan source.
