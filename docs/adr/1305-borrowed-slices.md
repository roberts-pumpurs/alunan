# 1305. Pass a borrowed byte range through MLIR calls

## Can the next environment entry change the result of a scan?

```sh
rg -n 'fn encode|fn checkName|&data\[start\.\.end\]|find\(' examples/task-command/src/lib.alu
rg -n 'fn find|while i|data\[i\]|data.len' src/library/find.alu scripts/mlir/scalar/fixtures/borrowed-slices.alu
```

Follow `encode` in the [task command](../../examples/task-command/src/lib.alu).
It borrows one entry and passes it to `checkName`. For `KEY=value`,
[`find`](../../src/library/find.alu) returns 3. If the entry has no
`=`, the search stops at the end of that entry. A delimiter in a later
entry cannot extend the name.

The [standalone caller](../../scripts/mlir/scalar/fixtures/borrowed-slices.alu)
fixes the range at `[1..5]` and the delimiter at byte 61. In `=ABCDx=y`
the scan sees `ABCD` and returns 4. Starting at the original pointer
would return 0. If the callee used `strlen` on the shifted pointer,
it would see seven bytes and find the next delimiter at offset 5.

The [driver](../../scripts/mlir/scalar/bench.py) also checks an empty
range, `[1..1]`. With `:KEY=value` it returns 0. The four-byte range
returns 3 on the same input. A missing argument gives 11. An argument
shorter than the required end gives 12.

Compare the fixture with both functions when the task command changes.
The fixture keeps the call and the indexed loop. It omits the parser,
the variable entry offsets, the result refinement and the duplicate
check. Its locations refer to the standalone file.

## How does the callee know where to stop?

```sh
rg -n 'static Bytes argument|strlen\(argv|Op::Slice\(' src/adr_0039_native_backend
rg -n 'verify_indices|minimum|strlen|llvm.getelementptr|arith.subi|func.call' scripts/mlir/scalar/lower.py
```

The [scalar reader](../../scripts/mlir/scalar/lower.py) accepts one
[checked arm64 macOS graph](../../scripts/mlir/checked_ir.py).
At a guarded argument load it borrows the pointer and calls `strlen`
once. Process arguments cannot contain NUL. Each `Bytes` local now
travels through branches and helper calls as a pointer followed by an
`i64` byte count. Follow both operands in the emitted MLIR to trace
one source value. This extra operand preserves an end that the
[old pointer alone](1304-indexed-scan.md) could lose.

The supported subset is read-only `Bytes` with constant `usize`
endpoints. The false edge of `data.len() < 5` proves that this
particular value has at least five bytes. At a join the minimum must
hold on every incoming path. The reader requires
`start <= end <= minimum` before it emits a slice. Equal endpoints
give a length of zero. Alunan accepts `&data[1..data.len()]` after
the same guard. The reader rejects that dynamic endpoint.

As in the [C backend](../../src/adr_0039_native_backend/mod.rs),
the new pointer is `data + start` and the length is `end - start`.
The reader emits both operations at the slice location. It adds
no copy or second bounds test. The loop compares the unsigned index
with the supplied length before each load. The reader relies on
the checked graph, the lifetime of the argument storage, the target
ABI and LLVM. The experiment leaves the default backend unchanged.

## What goes wrong with a wider range?

Changing the guard to `data.len() < 4` makes `dump-ir` reject
`&data[1..5]` at line 14, column 19. It emits no graph.
The [reader tests](../../scripts/mlir/scalar/test_lower.py) change
the graph after checking. They bypass the guard, reverse the endpoints,
exceed the proved end and substitute another argument.

The [linked test](../../scripts/mlir/scalar/test_bench.py) changes
`arith.subi` to `arith.addi` in the emitted MLIR. The length becomes
six. On `:NAMExx=value` the scan then consumes both extra bytes and
returns 6. The same check that runs before timing requires 4 and empty
output on both streams.

## Reproduce the comparison

Use an arm64 Mac with Apple Clang and [LLVM and MLIR 21.1.8](0900-checked-mask-mlir.md#how-to-check-the-translation)
on `PATH`. Set `ALUNAN` to the absolute path of the release compiler.
Start at the repository root with a fresh output directory.

```sh
(
    set -e
    dir=scripts/mlir/scalar
    export HOME="$PWD/target/w11/home" TMPDIR="$PWD/target/w11/tmp"
    export CLANG_MODULE_CACHE_PATH="$PWD/target/w11/modules" XDG_CACHE_HOME="$HOME/cache"
    mkdir -p "$HOME" "$TMPDIR"
    python3 -B "$dir/test_lower.py"
    python3 -B "$dir/test_bench.py"
    python3 -B "$dir/bench.py" target/w11/paired --pairs 6
    cd target/w11/paired/borrowed-slices
    rg 'slice |call find' checked.dump
    rg 'strlen|getelementptr|subi|call @alunan_find' scalar.mlir
    llvm-dwarfdump --verify mask.o
    llvm-objdump -dr --line-numbers c.o mask.o
)
```

## What survived optimization?

At `94e0598c` the interpreter, optimized C and MLIR agreed on all
48 earlier inputs, ten four-byte cases and three empty-range cases.
The interpreter also matched the 13 new answers with the library
`find` in place of the standalone loop. A separate untimed check
varied each of the first six bytes independently between `0xff` and
`=`, then appended `x=`. All 64 combinations, five short arguments
and a missing argument matched across the library interpreter and
the two standalone binaries.

LLVM IR advances the pointer by one at line 14, column 19 and
passes it with length 4 at line 14, column 14. Both optimized
objects call `strlen` once, test for at least five bytes and
compare bytes at offsets 1 through 4 with 61. The compiler unrolled
the loop. The MLIR object's line table maps all four loads to line 4.
For the empty range, the MLIR object checks the first byte for NUL
and omits the scan. All 13 MLIR objects passed DWARF verification.

## Process costs on arm64 macOS

The [raw report](../../scripts/mlir/scalar/borrowed-slices-arm64-macos.json)
records 366 pairs, six per input. The [driver](../../scripts/mlir/scalar/bench.py)
ran the interpreter with an empty `PATH` and built both binaries
from the same source with default proofs. Apple Clang 21.0.0 compiled
the generated C. LLVM 21.1.8 compiled the MLIR translation. Both
targeted `arm64-apple-macosx11.0.0` at `-O2`. Each binary linked
only its own object. C ran first in the first pair and the order
alternated. The driver checked status and both output streams before
timing and on every launch.

The table covers the ten inputs to the four-byte program, including
guard failures. Each backend ran 60 times. Times are milliseconds.
The 95th percentile uses linear interpolation.

| Backend | Median wall | Wall range | Wall p95 | Median child CPU |
| --- | ---: | ---: | ---: | ---: |
| C | 6.80 | 3.89 to 287.77 | 43.75 | 2.31 |
| MLIR | 6.89 | 4.37 to 336.68 | 50.48 | 2.34 |

The spread exceeds the median gap. The M5 Max ran macOS 27.0.1
with 18 logical CPUs and a one-minute load average of 45.14.
Even `exit-0`, which compiled to two instructions, took a median
8.81 ms for C and 7.46 ms for MLIR over six launches each. These
times include process startup, output capture and exit. They cannot
resolve a difference in scan speed.

| Backend | Build ms | Object bytes | Linked bytes |
| --- | ---: | ---: | ---: |
| C | 122 | 680 | 49,952 |
| MLIR | 731 | 2,200 | 50,264 |

Build time sums one run of each top-level stage for the four-byte
program. Python lowering took 191 ms and the MLIR object driver
took 446 ms including inspection. Only the MLIR object includes
debug information. Filesystem caches were uncontrolled. The driver
did not measure allocations or peak memory.
