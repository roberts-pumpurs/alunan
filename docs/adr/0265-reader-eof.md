# 0265. Check that a second pull after EOF skips Input.read

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).
This extends the [finite cursor check](0260-fallible-cursor-machine.md).

## Question

Can a second pull consume a byte after the reader has reported EOF?
Both EOF and a byte of 255 make `nextIsZero` return `Ok(false)`.

```sh
file=tests/programs/fallible-cursor.alu
rg -n 'fn next|ended|Input.read|calls' "$file"
rg -n 'twice|nextIsZero|with Script|with Zero' verification/reader.alu.in
sed '/^fn main<A>/,$d' "$file" > target/reader.alu
cat verification/reader.alu.in >> target/reader.alu
target/debug/alunan dump-lean --machine --item installed target/reader.alu
```

Follow the guard in [Reader.next](../../tests/programs/fallible-cursor.alu).
A zero count sets `ended`. A count of one returns the byte, even when
the byte is zero. The [driver](../../verification/reader.alu.in) calls
`next` directly, then calls it through `nextIsZero<Reader>`. On the EOF
path, `Script` would supply 255 if the helper read again.

## Decision

The [exporter](../../src/adr_0102_lean.rs) accepts an exclusive receiver
with one unrefined `Bool` or `usize` field. A generic receiver must have
a concrete record at the call site. The [machine](../../verification/Alunan.lean)
uses `.boolCell` for the flag and keeps `.cell` for the count. The field
type determines the allowed input range and the types of loads, stores
and borrows. Both use the same loan and return rules.

The graph omits field names. To find `ended` in the
[proof](../../verification/ReaderChecks.lean), follow the last parameter
of the function returning `Result<Option<u8>, ReadError>`. Handler
captures precede that parameter. Each pull records the option or error,
the flag and the number of completed `Input.read` calls. The last edge
shows the restored flag and the handler's count in separate cells.
This lets the driver return the helper's answer unchanged.

## Evidence and limits

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py` with Lean 4.36.0. The test replaces only
`main` and checks the interpreter, native executable and exported machine.
The kernel checks both pulls within 192 steps per case.

| Mode | First pull | Second pull | Helper result | Reads | Final ended |
| --- | --- | --- | --- | --- | --- |
| 1 | None | None | Ok(false) | 1 | true |
| 2 | Some(0) | Some(0) | Ok(true) | 2 | false |
| 3 | Some(255) | Some(255) | Ok(false) | 2 | false |
| 0 | Some(255) | Err(Cancelled) | Err(Cancelled) | 2 | false |

Moving the guard below the read leaves both EOF replies and the flag
unchanged. The extra request breaks `latched`. Clearing the flag at EOF
instead lets the second pull return 255. Replacing `Cancelled` with
`Reset` breaks the error check even though the count and flag agree.

These four cases cover the reader and the specialized helper.
[ADR 0270](0270-scan-cleanup.md) checks allocation, cleanup and
the signed return value of `scan` separately.
