# Alunan language reference v1

```alu
fn exitStatus(status: usize) -> Int {
    if status <= 255 { toInt(status) } else { 2 }
}

fn main() -> Int { exitStatus(256) }
```

Save as `status.alu`. Run `alunan run status.alu`, then `echo $?`.
Expect 2. Change 256 to 37 and the exit status becomes 37.

* Read [grammar and precedence](grammar.md) and [types and inference](types.md).
* Check [integer types](#integer-types), [arithmetic](#arithmetic),
  [checked conversion](#checked-conversion) and [evaluation order](#evaluation-order).
* Follow [ownership and cleanup](ownership.md), [recoverable errors](errors.md),
  [effects and capabilities](effects.md), [modules](modules.md) and [scoped workers](concurrency.md).

Version 1 identifies this reference. The compiler remains experimental.
[Conformance cases](../../tests/conformance/README.md) record observed behavior
alongside the [intended rules](../adr/1200-language-reference.md).

## Check the task runner

```sh
(cd examples/tasks && alunan check --locked --bin run)
```

From the checkout root, this checks the [package](../../examples/tasks/alunan.toml)
and dependencies without launching tasks. Expect status 0 and no output.
[Locked mode](../adr/0068-packages.md) requires a current [lockfile](../../examples/tasks/alunan.lock).

When [two tasks fail with 37 and 19](../../examples/tasks/verify_run.py),
the [serial runner](../adr/0411-task-execution.md) returns 37. Follow
[`execute(runOne)`](../../examples/tasks/src/bin/run.alu) into
[`execute`](../../examples/tasks/src/lib.alu). It saves the first nonzero
status from a [prepared command](../../examples/task-command/src/lib.alu)
and calls `exitStatus` on completion. All tasks succeeding gives 0.
A launch failure returns 2 early.

## Integer types

```alu
fn count() -> u64 {
    let n: u64 = 1;
    n
}
```

Remove `: u64`. The initializer defaults to `usize`, so returning `n`
[fails even on a 64-bit target](../../tests/programs/fixed-width-mixed.alu).
Use `1u64` to select the type at the literal.

| Literal | Rule |
| --- | --- |
| `1` | Defaults to `usize`. Can take an expected `u32`, `u64`, `Int` or `i64` if it fits. |
| `-1` | Defaults to `Int`. The minus belongs to the literal. |
| `1u8` | One unsigned byte. |

`u8`, `u32` and `u64` have [fixed unsigned widths](../../tests/programs/fixed-width.alu).
[`i64`](../adr/0117-signed-record-results.md) is signed.
The target sets the width of `usize` and [`Int`](../adr/0122-signed-status.md).

| [Targets](../../src/adr_0069_compilation_targets.rs) | Bits | Largest `usize` | Largest `Int` |
| --- | ---: | ---: | ---: |
| `aarch64-apple-darwin`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-gnu` | 64 | 18446744073709551615 | 9223372036854775807 |
| `wasm32-wasip2`, `wasm32-wasip3`, `thumbv6m-none-eabi` | 32 | 4294967295 | 2147483647 |

Unsigned values start at zero. The [signed minimum](../../tests/library/signed-int.alu)
is −2ᴺ⁻¹ for N bits. Comparisons require matching types, use their signed
or unsigned order and return `Bool`. See `literal` in [lowering](../../src/adr_0036_compiler_architecture/lower.rs).

## Arithmetic

```alu
fn next(n: u32) -> u32 {
    if n < 4294967295 { n + 1 } else { n }
}
```

Change `<` to `<=`. Now the maximum can reach `n + 1`. Run
`alunan check tests/programs/fixed-width-overflow.alu` to see
[`cannot prove the sum fits u32`](../../tests/programs/fixed-width-overflow.alu).
Even `n + 1 - 1` must prove the intermediate sum fits.

Ordinary arithmetic preserves the operands' common type. A [missing proof](../../src/adr_0041_indexing_and_arithmetic.rs)
stops compilation.

| Operations | Integer types | Required proof |
| --- | --- | --- |
| [`+`, `-`, `+=`, `-=`](../adr/0041-indexing-and-arithmetic.md) | `usize`, `u32`, `u64` | The sum fits or the difference is nonnegative. |
| [`*`](../adr/0166-unsigned-products.md) | `usize`, `u8`, `u32`, `u64` | The [product](../../tests/programs/unsigned-product.alu) fits. |
| [`/`, `%`](../adr/0156-unsigned-division.md) | `usize`, `u8`, `u32`, `u64` | The divisor is nonzero. [Division](../../tests/programs/unsigned-division.alu) rounds down. The remainder is below the divisor. |

[Signed arithmetic](../../tests/packages.rs#L2242) and
[byte addition and subtraction](../../tests/conformance/run.py) are
[unsupported](../../tests/cli.rs).

```alu
fn advance(n: u32) -> Result<u32, Overflow> {
    checkedAdd(n, 1)
}
```

For `usize`, `u32` and `u64`, `checkedAdd` returns `Ok(sum)` or
`Err(Overflow)` at runtime. [Checking success](../../tests/programs/fixed-add.alu)
proves a repeated sum fits if the operands stay unchanged.
[Discarding the result](../../tests/programs/fixed-add-unchecked.alu) loses
that fact. Use `wrappingAdd` for a sum modulo 2ᴺ.

## Checked conversion

```alu
fn code() -> Int { toInt(2147483648) }
```

Save as `width.alu` and [switch targets](../adr/0069-compilation-targets.md).

```sh
alunan check --target aarch64-apple-darwin width.alu
alunan check --target wasm32-wasip2 width.alu
alunan check --target wasm32-wasip3 width.alu
```

Only the first [check](../../tests/incremental.rs) passes. Try `2147483647`
to pass all three. [`toInt`](../adr/0414-checked-int-conversion.md) preserves
a `usize` value when the [checker](../../src/adr_0061_constraint_checking.rs)
proves it fits `Int`. [Reassignment](../../src/adr_0114_unsigned_bits.rs)
can invalidate the proof. The [conversion](../../tests/programs/checked-int.alu)
adds [no runtime branch](../../tests/checked_int.rs).

The [task runner](../../examples/tasks/src/lib.alu) applies a narrower rule.
[`toInt(256)` is 256, but `exitStatus(256)` is 2](../../tests/conformance/status/src/main.alu).
The guard limits [native statuses](../adr/0122-signed-status.md) to 0 through 255.
[WASI commands](../adr/0087-wasi-commands.md) report
[success for zero and failure otherwise](../../tests/wasi.py).

## Evaluation order

```alu
fn small(n: usize) -> Bool { n <= 255 && toInt(n) < 8 }
fn outside(n: usize) -> Bool { n > 255 || toInt(n) < 8 }
```

Both [short-circuit operators](../adr/0036-compiler-architecture.md)
require `Bool`. The right side runs after true for `&&` and false for `||`.
Either path establishes `n <= 255`. Reverse either pair and
[the conversion fails checking](../../tests/conformance/run.py).
A successful `valid(a) || valid(b)` [cannot prove `valid(a)` alone](../../tests/programs/guard-either.alu).

An [`if`](../adr/0226-conditionals.md) tests a `Bool` and runs only
[the selected branch](../../tests/programs/else-if.alu).
See [a skipped write](../../src/adr_0036_compiler_architecture/tests.rs),
[a fallback call](../../tests/programs/guard-or.alu) and
[operator precedence](grammar.md#operator-precedence) in the
[grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop).

```alu
if add(mark(b"A"), mark(b"B")) == mark(b"C") { return 1; }
```

Run `alunan run docs/reference/order.alu`. The [program](order.alu)
prints A, B and C on separate lines. Ordinary operands and positional
arguments currently run left to right. This order remains provisional.
See [lowering](../../src/adr_0036_compiler_architecture/lower.rs)
and the [native ordering decision](../adr/0039-native-backend.md).
