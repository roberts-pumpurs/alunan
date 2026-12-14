# 0025. Distinguish borrowed bytes from validated text

Status: Proposed

## Context

Will [grep](../../examples/grep.alu) print a matching line containing
the byte `0xFF`? Search for `type Bytes`, then follow `Input.read`
through `matches` to `Output.line`. None of those operations needs to
decode characters. A reader still needs the [host contracts](../grep.md#provisional-host-and-library-contracts)
to verify that the handlers preserve the bytes.

## Proposal

Use `&[u8]` for borrowed bytes. In grep, `Bytes` is a local alias for
that type. Use `b'\n'` for one byte and `b"ark"` for a borrowed byte
literal. Lengths and offsets count bytes.

Try `&str` for borrowed UTF-8 text. Make validation explicit when a
program needs text. Return a view of the same storage on success.

```text
fn utf8(bytes: &[u8]) -> Result<&str from bytes, Utf8Error>
```

The [return dependency](0024-permission-aliases.md) prevents the owner
from modifying the bytes while the text view is live. Omitting `needs`
rules out allocation. A reader can search for `utf8` to find where a
program pays for validation and can fail.

Requiring text at the input boundary would make grep reject or alter
lines it could otherwise search. A byte-oriented API leaves text users
with an extra conversion to check. Owned string storage, Unicode
normalization and text indexing remain open.

## Checks for the prototype

1. Match `ark` in `b"ark\xFF\n"` and print every byte unchanged.
   Reject the same byte sequence in `utf8` at offset 3.
2. Validate `b"caf\xC3\xA9"` without allocating. The input has five
   bytes. Reject a refill while the caller still uses the text view.
3. Split the two bytes of the last character across reads. Grep must
   preserve both bytes even though neither fragment is valid UTF-8 alone.
