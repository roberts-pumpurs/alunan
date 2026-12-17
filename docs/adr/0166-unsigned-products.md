# 0166. Prove each unsigned product fits

Status: Accepted for the prototype

## Question

Can a long port number overflow before the WebSocket client rejects it?

```sh
rg -n 'fn decimal|value \*|limit|decimal\(' src/library/uri.alu
rg -n 'Binary::Mul|max8|fits\(' src/adr_0061_constraint_checking.rs
```

[The parser](../../src/library/uri.alu) accepts a limit of at most
65535. It starts at zero and returns as soon as the value exceeds
the limit. Follow that return to see why the next iteration starts
with at most 65535. The largest product is 655350. Adding a digit
gives at most 655359, which fits even a 32-bit `usize`. The branch
after the addition checks the port range. The compiler proves that
the arithmetic leading up to it fits.

## Decision

Use `*` with two operands of the same unsigned type. The result has
that type. Use `u8`, `u32`, `u64` or `usize`. Write byte literals
with a suffix, as in `15u8 * 17u8`. Multiplication shares precedence
with [division and remainder](0156-unsigned-division.md). Evaluate
chains left to right, before addition and subtraction.

The [checker](../../src/adr_0061_constraint_checking.rs) represents
each product as a mathematical integer in Z3. It must prove the
product fits the operand type on every path that reaches it. The
target sets the width of `usize`. For example, `65536 * 65536` fits
a 64-bit word. On a 32-bit target even `65536 * 65536 * 0` fails at
the first product. The same rule applies inside a `comptime` call.

A product of two variables can exceed the solver's budget. A failed
proof rejects the program. Follow each operand to the branch or
parameter bound that limits it. The generated code has no overflow
branch to search for.

## Checks

[The arithmetic program](../../tests/programs/unsigned-product.alu)
exercises precedence, guarded products and compile-time evaluation.
[CLI tests](../../tests/cli.rs) check intermediate overflow and target
width. The [Lean model](../../verification/Alunan.lean) rejects an
out-of-range product even in a hand-written graph.

On Cortex-M0 the toolchain's 64-bit multiply helper lacks a stack
size record. Compile [the board helper](../../src/adr_0071_host_environments/startup.c)
with the firmware so the stack checker can follow the call. It uses
32-bit multiplies and retains carries from the low halves.
[The board program](../../tests/library/board-division.alu) reads a
sensor byte to exercise the linked arithmetic at run time.

## Checking the same loop in several binaries

Run the following command in `examples/websocket` with a fresh cache.

```sh
HOME=$(mktemp -d) ../../target/debug/alunan check --trace --locked
```

Search the trace for `decimal`. The library and three binaries check
the same loop. Previously the [symbolic query](0061-constraint-checking.md)
allowed a maximum word as small as the largest literal. A product could
overflow that word even with the port bound. The checker then tried the
exact target width separately for the product and sum. In one cold run
the product took 277 ms in one binary and exhausted the five-second
function budget in the next. Checking either binary alone passed.

For a function with a `usize` product, require the symbolic maximum
to be at least 4,294,967,295. Every [supported target](../../src/adr_0069_compilation_targets.rs)
has at least 32 bits. The query still includes the selected target.
Keep smaller symbolic bounds for other loops. Applying the same floor
to all functions exhausted the budget in IPv4, IPv6 and Base64 checks.

With [isolated solver contexts](0061-constraint-checking.md#repeat-a-proof-after-a-cache-hit),
the four combined queries took 56 to 59 ms in a cold x86-64 Linux
target check. The [package test](../../tests/incremental.rs) checks the whole
package with an empty cache and then selects the named client. The
[width test](../../tests/cli.rs) still rejects `65536 * 65536` on wasm32.
