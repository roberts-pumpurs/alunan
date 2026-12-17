# 1301. Lower the process argument count through MLIR

## Why does the task guard return 2 with 255 user arguments?

```alu
fn main(argv: &[Bytes]) -> Int { exitStatus(argv.len()) }
```

```sh
rg -n 'firstFailure|exitStatus|toInt' examples/tasks/src/{lib,bin/cached}.alu
rg -n 'let argv =|chain\(opts.args' src/adr_0058_tooling_defaults.rs
rg -n 'Arguments.*argc|status >= 0' src/adr_0039_native_backend/mod.rs
```

The [cached runner](../../examples/tasks/src/bin/cached.alu) passes the
first failed task's status to [`exitStatus`](../../examples/tasks/src/lib.alu).
The [benchmark](../../scripts/mlir/scalar/bench.py) extracts that helper
and supplies the caller above. The argument count can cross the helper's limit
without a rebuild. The experiment leaves task scheduling and child
processes out of the program.

Count the program name. The interpreter prepends the source path to the
arguments after `--`. The C entry point uses `argc`, which includes
`argv[0]`. With 254 user arguments the helper converts 255 to `Int`.
With 255 it sees 256 and returns 2. Zero user arguments give a count of
one. The [constant cases](1300-checked-scalar-mlir.md) still test the
helper at zero and at 2⁶³.

## Decision

Accept one more entry signature in the [scalar reader](../../scripts/mlir/scalar/lower.py).
A borrowed argument list supports just one operation, `.len()`. The
trusted [dump header](../../scripts/mlir/checked_ir.py) must still name
version 1, `aarch64-apple-darwin` and 64-bit words. The reader uses
the checked parameter type and the operand of `.len()`. It does not read
the Alunan source or recognize the helper by name.

Search for `ARGV`, `%argc` and `arith.extui` in the reader. The public
entry point passes the nonnegative 32-bit count to the private Alunan
function. At each `.len()` the reader zero-extends the count to the
target's 64-bit `usize`. Only the count crosses a block edge when the
next block needs the argument list. This works because the reader rejects
every other use of the list, including a bounds-checked read of
`argv[0]`. Supporting that read would require the argument pointer,
the byte representation and the bounds proof. A failed translation
stops the build. The MLIR executable links no generated C.

The standalone dump locates the guard at line 2, column 8. Follow
`exitStatus` back to line 252 of the task library for the original
comparison. To check the extraction, compare the constant, branch and
both return paths with the package graph. The package qualifies the
function name and assigns a different function number.

```sh
(cd examples/tasks && "$ALUNAN" dump-ir --locked --bin cached) |
    rg '^fn .*exitStatus' -A12
```

A 32-bit WASI check rejects this entry signature before it emits a
graph. To test the reader separately, change only `word-bits 64` to
`word-bits 32` in a checked arm64 dump. The reader must reject it
before it emits a module.

## Which error can a process status hide?

The process entry point maps any result outside 0 through 255 to 2.
If a broken helper returns 256, the direct caller still exits with 2.
The second caller compares the full result before the process converts it.

```alu
fn main(argv: &[Bytes]) -> Int {
    if exitStatus(argv.len()) == 2 { 2 } else { 41 }
}
```

All three engines matched the expected statuses below. Both output
streams stayed empty. With one user argument the count itself is 2,
so the comparison succeeds on both sides of the guard.

| User arguments | Count | Direct | Comparison |
| ---: | ---: | ---: | ---: |
| 0 | 1 | 1 | 41 |
| 1 | 2 | 2 | 2 |
| 253 | 254 | 254 | 41 |
| 254 | 255 | 255 | 41 |
| 255 | 256 | 2 | 2 |
| 256 | 257 | 2 | 2 |

The [mutation test](../../scripts/mlir/scalar/test_bench.py) changes the
helper's MLIR constant to 256 and leaves the process limit at 255.
LLVM accepts the changed module. All six direct statuses still match.
With 255 user arguments the comparison returns 41. The same check that
runs before sampling rejects the executable.

## Reproduce the run

Use an arm64 Mac, Apple Clang and [LLVM and MLIR 21.1.8](0900-checked-mask-mlir.md#how-to-check-the-translation)
on `PATH`. Set `ALUNAN` to the absolute path of the compiler.
Run at the repository root with a fresh output directory.

```sh
(
    set -e
    dir=scripts/mlir/scalar
    export HOME="$PWD/$dir/.local" TMPDIR="$PWD/$dir/.local/tmp"
    mkdir -p "$TMPDIR"
    python3 -B "$dir/test_lower.py"
    python3 -B "$dir/test_bench.py"
    python3 -B "$dir/bench.py" "$dir/.local/paired" --pairs 6
    cd "$dir/.local/paired"
    rg 'zext|DILocation' argv/mask.ll
    llvm-objdump -d argv/c.o argv/mask.o
    llvm-dwarfdump --verify */mask.o
)
```

The [object driver](../../scripts/mlir/object.py) uses the name `mask.o`
for each MLIR object. Before optimization, the direct caller's LLVM IR
locates the extension at line 5, column 45 and the call at line 5,
column 34. After optimization both backends emit the same four
instructions. The first argument arrives in `w0`.

```asm
mov  w8, #2
cmp  w0, #256
csel w0, w0, w8, lo
ret
```

For counts below 256, `csel` returns the incoming count. Otherwise it
returns 2. The MLIR line table points to line 2 for the comparison.
Both comparison callers retain a test against 2 and a conditional
comparison against 255. All nine MLIR objects passed DWARF verification.

## Results on arm64 macOS

The [version 2 report](../../scripts/mlir/scalar/argv-arm64-macos.json)
records the commands, input hashes, disassembly and individual pairs at
`71e50855`. The run used the debug Alunan compiler for `18b0b160`,
default proofs, Apple Clang 21.0.0 and LLVM 21.1.8. Both native builds
targeted `arm64-apple-macosx11.0.0` at `-O2`. The M5 Max ran macOS
27.0.1 with 18 logical CPUs and a one-minute load average of 22.64.

The driver runs the interpreter with an empty `PATH`, then builds C
and MLIR once each from the same file. Each command receives the same
number of `x` arguments. Only the length of the list is observable.
The driver checks all 19 inputs against explicit expectations before
timing any of them. Each pair starts two fresh processes and checks
both results again. C starts the first pair and the order alternates.

The table covers the two live callers, six counts and six pairs per
count. Each backend ran 72 times. Times are milliseconds. The 95th
percentile uses linear interpolation.

| Backend | Median wall | Wall range | Wall p95 | Median child CPU |
| --- | ---: | ---: | ---: | ---: |
| C | 5.59 | 4.20 to 18.85 | 8.43 | 2.58 |
| MLIR | 5.63 | 4.28 to 12.05 | 9.88 | 2.72 |

The median gap was 0.04 ms. Variation between launches exceeded that
gap. The seven constant cases took a median 5.31 ms for C and 5.20 ms
for MLIR. The measurements include startup, output capture and exit.
They cannot distinguish the cost of the guard or predict task throughput.

| Caller | Backend | Build ms | Object bytes | Linked bytes |
| --- | --- | ---: | ---: | ---: |
| Direct | C | 127 | 520 | 16,784 |
| Direct | MLIR | 797 | 1,896 | 17,096 |
| Comparison | C | 113 | 536 | 16,784 |
| Comparison | MLIR | 647 | 1,928 | 17,112 |

Each build time sums one run of the top-level stages. The MLIR object
driver took 506 and 413 ms, including tool startup, conversion,
optimization, object emission and inspection. The MLIR objects include
debug information and absolute paths. C compiled without debug information.
Filesystem caches were uncontrolled. The run did not measure allocations
or peak memory. It gives no basis for changing the default backend.
