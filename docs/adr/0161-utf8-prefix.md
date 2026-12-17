# 0161. Validate UTF-8 across fragments

Status: Accepted for the prototype

## Question

A text fragment ends in `F0 9F`. Can the WebSocket server answer a
ping before the next fragment supplies `8C 8D`? What if the first
fragment ends in `ED A0`?

```sh
rg -n 'fn utf8Prefix|incomplete' src/library/bytes.alu
rg -n 'fn append|validated|fn finish|Opcode.Ping' examples/websocket/src/frames.alu
rg -n 'utf8_lengths|Utf8Offset' src/adr_0061_constraint_checking.rs
```

The [frame loop](../../examples/websocket/src/frames.alu) keeps the
first two bytes of a split character in the message buffer. A ping
uses the control buffer. The next continuation completes the character.
In the second case the [validator](0025-bytes-and-text.md#runtime-validation)
already knows the sequence is invalid. The peer gets a close with
code 1007 even if it sends nothing else.

## Decision

Import [utf8Prefix](../../src/library/bytes.alu) from `core::bytes`.

```alunan
pub fn utf8Prefix(data: Bytes) -> Result<{ n: usize | n <= data.len() }, Utf8Error>
```

A complete input returns its length. An incomplete final character
returns the offset of its first byte. Keep the remaining one to three
bytes for the next call. An invalid sequence returns the original
error with its offset relative to this slice. At the end of the stream
use `utf8` or `validUtf8` on the remaining bytes. A truncated character
then counts as an error.

The [checker](../../src/adr_0061_constraint_checking.rs) records the
input length at each direct `utf8` call. On failure, `error.offset()`
is strictly less than that length. Copies, moves and borrowed matches
preserve the bound. A branch carries the length of the input it chose.
An error from an unrelated call or an extracted wrapper has no such
bound. These lengths exist only in the solver. The validator still
checks the bytes at runtime.

## WebSocket use

`MessageState.append` validates each nonfinal text fragment starting
at the first unvalidated byte. `finish` checks the remaining suffix,
then delivers the whole message. Each fragment revisits at most three
old bytes. An empty continuation preserves a split character. Binary
messages skip text validation.

The count alone cannot certify later contents of a mutable buffer.
Follow `Session.readFrame` to see why the prefix stays valid. Each
append writes after the previous bytes. Only the private frame module
can construct a text message from those checks. External callers use
`textMessage` to check the entire input.

The two header bytes can also establish an error before any more
input arrives. Check the fragment transition before reading an extended
length. Reject a control frame with an extended length, a missing final
bit or a one-byte close payload before reading the mask or payload.
These errors use code 1002.

## Evidence

Run `cargo test --locked -- utf8_error_offset core_codecs` for the
[index checks](../../src/adr_0061_constraint_checking.rs) and
[split characters](../../tests/library/codecs.alu). Run
`python3 tests/wasi.py` to check both WASI profiles without host
imports for the codec program.

Run `sh examples/websocket/verify-all.sh`. The [wire tests](../../examples/websocket/verify.py)
leave the sender open after an invalid prefix. Both roles must send
the expected close before the test supplies another byte. Separate
exchanges split valid characters across continuations and pings.
