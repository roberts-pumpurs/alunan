# Alunan language reference v1

This edition covers [grammar and precedence](grammar.md),
[types and inference](types.md),
[integer types](#integer-types), [arithmetic](#arithmetic),
[checked conversion](#checked-conversion), [evaluation order](#evaluation-order),
[ownership and cleanup](ownership.md), [recoverable errors](errors.md),
[effects and capabilities](effects.md), [modules](modules.md) and
[scoped workers](concurrency.md).
Version 1 identifies this reference. The compiler remains experimental.
The rules state the intended behavior. The [conformance cases](../../tests/conformance/README.md)
record what the compiler accepts, rejects, and executes.
[ADR 1200](../adr/1200-language-reference.md) explains the distinction.

## Check the task runner

With `alunan` on your path, run this command from the checkout root.

```sh
(cd examples/tasks && alunan check --locked --bin run)
```

Expect exit status 0 and no output. The compiler checks the
[`tasks` package](../../examples/tasks/alunan.toml) for `run` and its dependencies
without launching tasks. [`--locked`](../adr/0068-packages.md) requires a
current [lockfile](../../examples/tasks/alunan.lock).

Why does the [serial runner](../adr/0411-task-execution.md) return 37
when [two tasks fail with 37 and then 19](../../examples/tasks/verify_run.py)?

1. [`main`](../../examples/tasks/src/bin/run.alu) calls `execute(runOne)`.
   In the [runner library](../../examples/tasks/src/lib.alu), `execute`
   calls that function as `batch`.
2. `runOne` gets a `ToolOutput` through `captureOne` and
   [`runPrepared`](../../examples/task-command/src/lib.alu). It calls
   `complete`, which records the outcome, forwards output, and returns
   `Ok(result.status)`.
3. On `Ok(status)`, `execute` saves the first nonzero `usize` in
   `firstFailure`. On normal completion it returns `exitStatus(firstFailure)`.
   With no failures the value stays zero. If a tool fails to start,
   `toolFailure` returns 2 early.

## Integer types

For a width of N bits, unsigned values range from 0 through 2ᴺ − 1.
Signed values range from −2ᴺ⁻¹ through 2ᴺ⁻¹ − 1.
`u8`, `u32`, and `u64` are unsigned. [`i64`](../adr/0117-signed-record-results.md)
is signed. Their widths are fixed. The target sets the width of
unsigned `usize` and signed [`Int`](../adr/0122-signed-status.md).

| [Targets](../../src/adr_0069_compilation_targets.rs) | Bits | Largest `usize` | Largest `Int` |
| --- | ---: | ---: | ---: |
| `aarch64-apple-darwin`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-gnu` | 64 | 18446744073709551615 | 9223372036854775807 |
| `wasm32-wasip2`, `wasm32-wasip3`, `thumbv6m-none-eabi` | 32 | 4294967295 | 2147483647 |

Without an expected type, `1` defaults to `usize` and `-1` to `Int`.
An unsuffixed decimal literal can take an expected `u32`, `u64`, `Int`,
or `i64` type if it fits.
Write `1u8` for a byte. Minus belongs to a negative literal.
Variables keep their types. Equal widths never imply an implicit conversion.
Comparisons require matching types, use their signed or unsigned order,
and yield `Bool`.

See `literal` in [lowering](../../src/adr_0036_compiler_architecture/lower.rs),
the [signed limits](../../tests/library/signed-int.alu),
[fixed-width counters](../../tests/programs/fixed-width.alu), and the
[rejected assignment](../../tests/programs/fixed-width-mixed.alu) of `usize` to `u64`.

## Arithmetic

Both operands must have the same type. The result keeps that type.
The checker must prove each operation safe on every path that reaches it.
If the proof fails, compilation stops. Ordinary arithmetic never wraps.

| Operations | Integer types | Required proof |
| --- | --- | --- |
| [`+`, `-`, `+=`, `-=`](../adr/0041-indexing-and-arithmetic.md) | `usize`, `u32`, `u64` | The sum fits or the difference is nonnegative. |
| [`*`](../adr/0166-unsigned-products.md) | `usize`, `u8`, `u32`, `u64` | The product fits. |
| [`/`, `%`](../adr/0156-unsigned-division.md) | `usize`, `u8`, `u32`, `u64` | The divisor is nonzero. |

Division rounds down. The remainder is less than the divisor.
Signed arithmetic is unsupported. The [signed tests](../../tests/packages.rs#L2242)
reject `-1 + 1` with `operator does not accept Int`. The
[diagnostic cases](../../tests/conformance/run.py) also reject `+` and
`-` on bytes. Search for `fn byte` to compare them with `*`, `/`, and `%`.

In `n + 1 - 1` the addition must fit even though the final value would be `n`.
Run this [overflow case](../../tests/programs/fixed-width-overflow.alu).

```sh
alunan check tests/programs/fixed-width-overflow.alu
```

Expect `cannot prove the sum fits u32` at `n + 1`. The guard
`n <= 4294967295` admits the maximum. Use `n < 4294967295` to exclude it.
A [failed proof](../../src/adr_0041_indexing_and_arithmetic.rs) can also
mean the checker lacks a bound.

For `usize`, `u32`, and `u64`, `checkedAdd(a, b)` returns `Ok(sum)` or
`Err(Overflow)` at runtime. `wrappingAdd(a, b)` returns the sum modulo
2ᴺ. Compare [propagating the error](../../tests/programs/fixed-add.alu)
with [discarding the result](../../tests/programs/fixed-add-unchecked.alu).
Only the success path proves the next sum fits for unchanged operands.
See also the [product](../../tests/programs/unsigned-product.alu),
[quotient and remainder](../../tests/programs/unsigned-division.alu),
and [rejected operands](../../tests/cli.rs).

## Checked conversion

[`toInt`](../adr/0414-checked-int-conversion.md) takes one `usize` and
preserves its value as an `Int`. The [checker](../../src/adr_0061_constraint_checking.rs)
must prove the current value fits. Removing the guard or
[reassigning the variable](../../src/adr_0114_unsigned_bits.rs) can invalidate the proof.

```alu
pub fn exitStatus(status: usize) -> Int {
    if status <= 255 { toInt(status) } else { 2 }
}
```

The [runner](../../examples/tasks/src/lib.alu) preserves 0 through 255
and returns 2 for larger values. The [status package](../../tests/conformance/status/src/main.alu)
compares `exitStatus(256)` with 2 and `toInt(256)` with 256. The guard enforces
the [native command range](../adr/0122-signed-status.md). The conversion
adds no runtime branch. See the [boundary calls](../../tests/programs/checked-int.alu)
and [generated C check](../../tests/checked_int.rs).

To check [target selection](../adr/0069-compilation-targets.md), save
`fn code() -> Int { toInt(2147483648) }` as `width.alu` in an empty directory.

```sh
alunan check --target aarch64-apple-darwin width.alu
alunan check --target wasm32-wasip2 width.alu
alunan check --target wasm32-wasip3 width.alu
```

The first check passes. Both WASI checks report
``cannot prove the `toInt` argument fits Int``. Change the argument to
`2147483647` and all three pass. These are check-only results.
[WASI commands](../adr/0087-wasi-commands.md) report success for zero
and failure for nonzero results. See the [target change tests](../../tests/incremental.rs)
and [WASI command cases](../../tests/wasi.py).

## Evaluation order

The [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
groups these operators in order of decreasing precedence.
`!` comes first, followed by `* / %`, then `+ -`, then comparisons
`== != < <= > >=`, then `&&`, then `||`. Parentheses override grouping.
Binary operators at the same level group left to right. For example,
`9 / 2 * 4` yields 16.

**Provisional.** Alunan evaluates ordinary binary operands and positional
arguments left to right. In [order.alu](order.alu), both arguments to
`add` run before the right side of `==`. Run `alunan run docs/reference/order.alu`
to see `A`, `B`, and `C` on separate lines. See `Kind::Binary` and
`call_arguments` in [lowering](../../src/adr_0036_compiler_architecture/lower.rs)
and the [native ordering decision](../adr/0039-native-backend.md).

An [`if`](../adr/0226-conditionals.md) tests a `Bool` and executes only
the selected branch. An `else if` tests its condition only if earlier
tests failed. In `exitStatus` the selected branch supplies the function's
`Int` result. See the [observable test order](../../tests/programs/else-if.alu).

[`&&` and `||` short-circuit](../adr/0036-compiler-architecture.md).
Both operands must be `Bool`. For `n: usize`, both examples establish
`n <= 255` before conversion.

* `n <= 255 && toInt(n) < 8` evaluates the right side only if the left is true.
* `n > 255 || toInt(n) < 8` evaluates the right side only if the left is false.

Reversing either pair puts `toInt(n)` before its guard and fails checking.
Search for `toInt(n)` in the [diagnostic cases](../../tests/conformance/run.py).
In the [status package](../../tests/conformance/status/src/main.alu),
changing `exitStatus(255)` to `exitStatus(256)` skips `observe(b"and", 0)`
and reaches `observe(b"or", 256)`. Both programs return zero.

See `branch` in [lowering](../../src/adr_0036_compiler_architecture/lower.rs),
the [skipped write](../../src/adr_0036_compiler_architecture/tests.rs),
and the [fallback call](../../tests/programs/guard-or.alu).
After `valid(a) || valid(b)` succeeds, [assuming `valid(a)` alone](../../tests/programs/guard-either.alu)
fails because only `b` may be valid.
