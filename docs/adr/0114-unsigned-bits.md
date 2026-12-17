# 0114. Make byte conversions and shifts explicit

Status: Accepted for the prototype

Scope: [Language guarantees](README.md#language-guarantees)

## Question

Which bytes of a WebSocket length reach the wire? Can a shift invoke
undefined behavior in the generated C?

```sh
rg -n 'fn prefix|fn length|readShort' examples/websocket/src/frames.alu
rg -n 'readBig|writeBig|lowByte|shift' src/library/bytes.alu
rg -n 'Op::Bits|unsigned_bits' src
```

Start at the [frame header](../../examples/websocket/src/frames.alu).
Follow the two extended lengths into [core](../../src/library/bytes.alu).
The shift count and byte order appear in the Alunan source. To check a
variable shift, follow the guard or parameter bound that proves its
count fits. A reader still needs the target to know the width of usize.

## Decision

Use the unsigned type of the first operand for the result. A byte
literal such as `0x80u8` has the same value and type as `128u8`.
Hexadecimal integer literals accept a lowercase `0x` prefix, either
case of digit and the existing width suffixes. A mutable u8 local can
hold a new byte. The [counter](0041-indexing-and-arithmetic.md) rules
for addition and subtraction stay unchanged.

| Operation | Contract |
| --- | --- |
| bitAnd, bitOr, bitXor | Both operands have the same unsigned type. |
| shiftLeft, shiftRight | The count is usize. Prove it is less than the operand width. Shift in zeros and drop bits outside the width. |
| rotateLeft | Reduce the usize count modulo the width. Zero and whole turns preserve the input. |
| widenU32 | Convert u8 exactly. |
| widenUsize | Convert u8 or u32 exactly on all supported targets. |
| widenU64 | Convert u8, u32 or usize exactly. |
| lowByte | Keep the low eight bits of a u32, u64 or usize. |

The checker rejects an unproved shift at the call. It emits no masking
or fallback branch for shifts. A rotation masks both complementary
counts so even a zero rotation avoids a shift by the width. The
[interpreter](../../src/adr_0114_unsigned_bits.rs) applies the target
width during compile-time evaluation too.

The [constraint checker](../../src/adr_0061_constraint_checking.rs)
preserves values across widening. It knows a bitwise AND cannot exceed
either input. This proves that the [Base64](../../examples/base64/src/lib.alu)
index masked with 63 fits the alphabet. It uses a conservative range
for the other bit operations. A true identity involving several such
operations can still require an explicit guard.

## Evidence

Run `cargo test --locked unsigned_bits` and
`cargo test --locked mutable_slice_limits_and_shift_widths`. A shift by
32 on usize succeeds on the 64-bit target and fails on wasm32, even
after a cache hit on the other target. The [program](../../tests/programs/unsigned-bits.alu)
checks byte truncation, rotations and fixed widths in both engines.
