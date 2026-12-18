# Language conformance

Run the cases for [reference v1](../../docs/reference/README.md) from
the repository root with Python 3 and a 64-bit host compiler.
Native builds need Apple's Command Line Tools on arm64 macOS
or Zig on Linux. Set `ALUNAN` to an absolute path.

```sh
export ALUNAN="$PWD/target/debug/alunan"
python3 -B tests/conformance/run.py
python3 -B tests/conformance/ownership/run.py
python3 -B tests/conformance/effects/run.py
python3 -B tests/conformance/modules/run.py
python3 -B tests/conformance/concurrency/run.py
python3 -B tests/conformance/errors/run.py
python3 -B tests/conformance/grammar/run.py
python3 -B tests/conformance/types/run.py
```

[The runner](run.py) uses a temporary directory here for the package copy,
lock file, home, caches and binaries. Each command has a 120-second limit.

The [ownership runner](ownership/run.py) checks moves, loans and deferred
cleanup. Its native probe records the order of releases. See the
[ownership chapter](../../docs/reference/ownership.md) for the corresponding rules.

The [effects runner](effects/run.py) checks declarations and observes
native storage grants. The [modules runner](modules/run.py) relocates
an application, checks imports and compares the bytes produced by two
versions of a local source file. The [worker runner](concurrency/run.py)
checks borrow errors and records native launches, joins, parent reads
and releases.
The [error runner](errors/run.py) checks which rows reached stdout and
which row failed when the preview buffer grew by one byte.
The [grammar runner](grammar/run.py) checks syntax errors against the
formatter and compares printed values before and after grouping operators.
The [type checks](types/run.py) cover inference in the issue writer,
callbacks in the planner and byte comparisons in search.

## Find a case

* In [order.alu](../../docs/reference/order.alu), `A` and `B` mark the
  arguments to `add`. The right operand of `==` prints `C` last.
* [The status package](status/src/main.alu) calls
  [the task runner's `exitStatus`](../../examples/tasks/src/lib.alu)
  through a [path dependency](status/alunan.toml). The arguments print
  `last` then `next`. The package checks that 255 survives conversion and
  the runner maps 256 to 2 even though `toInt(256)` returns 256. Two calls
  to `checkedAdd` reach the largest `usize` and then report overflow.
* In [run.py](run.py), `main` changes `exitStatus(255)` to `exitStatus(256)`
  in the copy. Both versions exit zero. The original prints `and` and
  `kept` where the mutation prints `or`. The package uses native output
  even under `alunan run`. For the interpreter, `execute` replaces the
  import with the current `exitStatus` definition in a standalone file.
  It clears `PATH` to keep native build tools out of the replay. All three
  commands must produce the expected bytes with empty stderr.
* The `diagnostics` function in [run.py](run.py) checks signed addition,
  byte arithmetic, a missing operand, intermediate overflow, underflow,
  and unguarded `toInt`. Reversing the operands of `&&` or `||` puts a
  conversion or byte read before its guard. The `check` function finds
  the expected expression in the UTF-8 bytes after a multibyte comment.
  It checks the path, byte range, and message in the
  [JSON report](../../docs/adr/0700-check-diagnostics.md).
* The loop over `bits` checks the largest accepted `Int` conversion and
  `usize` sum and rejects the next value. The first multiplication in
  `65536 * 65536 * 0` must fit even though the final result would be
  zero. The host uses 64 bits.
  `wasm32-wasip2` and `wasm32-wasip3` use 32 bits and run only `alunan check`.
