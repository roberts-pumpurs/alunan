# 0156. Prove a divisor is nonzero before dividing

Status: Accepted for the prototype

## Question

How does the WebSocket client print the byte offset of invalid UTF-8?
Can formatting divide by zero or overwrite the end of the diagnostic?

```sh
rg -n 'textMessage|invalidText|formatInto' examples/websocket/src
rg -n 'count|left|dest' src/library/formatInto.alu
rg -n 'Binary::Div|divisor' src/adr_0061_constraint_checking.rs
```

[The client](../../examples/websocket/src/bin/command/mod.alu) gets
the first invalid byte offset from `Utf8Error`. It lends the unused
part of a 48-byte array to [formatInto](../../src/library/formatInto.alu).
The result type bounds the digit count by the length of that slice.
Follow the two loops to see why a short buffer retains its contents.
The type alone says nothing about writes on failure.

## Decision

Use `/` for the integer quotient rounded down and `%` for the remainder.
Both operands and the result have the same unsigned type, one of
`u8`, `u32`, `u64` or `usize`. Write byte operands with their suffix, as in
`255u8 % 10u8`. Both operators bind more tightly than addition and
subtraction. Evaluate a chain of these operators left to right.
A double slash still starts a line comment.

Require proof that the divisor is positive at the operation. A literal,
a parameter bound or a branch can supply the proof. A change to the
divisor needs a proof for its new value.

```alunan
fn pick(data: Bytes, offset: usize) -> u8 {
    if data.len() == 0 { return 0u8; }
    data[offset % data.len()]
}
```

Here the guard permits the remainder. The remainder is below the
divisor, so the index needs no second check. For a helper that takes
`d: { n: usize | n > 0 }`, follow the callers to find the proof.

The [checker](../../src/adr_0061_constraint_checking.rs) uses exact
integer operations for positive literal divisors. For variable divisors
it tracks bounds. Each result lies between zero and the dividend.
A quotient is zero exactly when the dividend is smaller than the
divisor. Dividing a positive value by a divisor greater than one
decreases it. These facts suffice for common loops. More complex
identities involving two variable operands can fail to prove.

The [interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
and [Lean model](../../verification/Alunan.lean) reject zero divisors
in unchecked graphs. The native and WASI backends emit ordinary
unsigned arithmetic. On ARMv6-M the toolchain's division helper
lacks [stack records](0078-interrupts-and-concurrency.md). The [board implementation](../../src/adr_0039_native_backend/runtime.c)
processes one dividend bit per iteration so the compiler can check
the helper's stack in the linked image. This costs up to 64 iterations per operation.

## Decimal output

`core::fmt::formatInto(value, dest)` accepts any of the four unsigned
types. It counts digits before writing them backwards into the prefix.
Zero takes one byte. Success returns the number of ASCII bytes written,
without padding, terminator or newline. The suffix stays untouched.
`Err(Full)` leaves the whole destination unchanged. The function
needs no allocation or host effects.

Run `cargo test --locked --test cli division` for rejected programs.
The [arithmetic](../../tests/programs/unsigned-division.alu) and
[decimal](../../tests/programs/decimal.alu) cases run in the standalone
corpus and [both WASI profiles](../../tests/wasi.py). The
[board test](../../examples/weather/verify.py) supplies a divisor
through the sensor register. The [client test](../../examples/websocket/verify.py)
checks an incomplete sequence after 50 two-byte characters. It expects
byte offset 100 before any connection attempt.
