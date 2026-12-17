# 1304. Lower a checked byte scan through MLIR

## Where does the name end in `A=B=C`?

```sh
rg -n 'checkName|find\(' examples/task-command/src/lib.alu
rg -n 'fn find|while i|data\[i\]|i \+=' src/library/find.alu scripts/mlir/scalar/fixtures/indexed-scan.alu
```

The [task runner](../../examples/task-command/src/lib.alu) checks
environment entries for duplicate names. Follow `encode` to `checkName`.
It takes the bytes before the first `=`, so `A=B=C` and `A=D` have the
same name. [`core::bytes::find`](../../src/library/find.alu) returns
offset 1 for both. If the delimiter is absent, it returns the byte length.

The [standalone scan](../../scripts/mlir/scalar/fixtures/indexed-scan.alu)
fixes the delimiter at 61 and borrows the first user argument.
It keeps the library's strict guard, indexed read, early return and
unit step. Compare both sources when the library changes. The fixture
omits the result refinement and the caller's slice and duplicate check.
Importing the library directly gives the graph a second source file
and a `u8` parameter. The reader still expects standalone locations.

The caller returns 11 for a missing argument. An empty argument gives
zero, as does a match at offset zero. Offsets through 255 pass through
unchanged. Larger results give 41 so a mistaken conversion of 256 to a
process status would give 2 and fail the comparison. The status alone
cannot distinguish two offsets above 255.

## Which bound protects the load?

```sh
rg -n 'block_arguments|verify_indices|llvm.getelementptr|llvm.load|arith.addi' scripts/mlir/scalar/lower.py
rg -n 'let argv =|chain\(opts.args' src/adr_0058_tooling_defaults.rs
rg -n 'static Bytes argument|strlen\(argv' src/adr_0039_native_backend/runtime.c
```

The [reader](../../scripts/mlir/scalar/lower.py) accepts one
[version 1 graph](../../scripts/mlir/checked_ir.py) for 64-bit arm64
macOS. The interpreter counts the source path in slot zero. Native
programs count the executable name there. The false edge of
`argv.len() < 2` protects the pointer load from slot one under the
[constant index rule](1303-argument-bytes.md).

The helper receives a pointer to a NUL-terminated argument. Its length
comes from `strlen`. Bytes above 127 occupy one byte each. A process
argument cannot contain an embedded NUL. Passing a subslice such as
`&value[0..1]` with this ABI would let the helper read past its end.
General slices need a separate length before this representation can
cover the task runner.

Follow `verify_indices` in the reader. In the checked dump, block
`b1` copies the counter `v2` to `v3` for the comparison. Block `b2`
copies it again to `v6` for the load. `IndexFacts` records which
locals still hold the same value. Only the true edge of the unsigned
`v3 < v0.len()` test establishes the bound for that value and that
byte pointer. Testing a different argument cannot justify the load.

At each join the reader keeps facts common to every incoming path.
If a later edge weakens a bound, the reader checks the affected blocks
again. In `b5`, the strict bound proves that adding one fits in
`usize`. The update invalidates facts about `v2`. The back edge passes
the new value as a block argument and the loop tests it again.

The reader accepts only an in-place increment by a constant one
under a proved bound. Functions that load argument pointers still
require forward edges. The [reader tests](../../scripts/mlir/scalar/test_lower.py)
cover an extra join before the increment and reject a bypass, a stale
index, a different pointer, a larger step and an unsupported effect.
The analysis assumes checked input. It does not prove termination,
the first-match property or the correctness of LLVM transformations.

Changing the guard to `i <= data.len()` makes `dump-ir` reject
`data[i]` at line 4, column 12. It emits no graph. A later change
can still break the program even if every dialect check passes.
The [linked tests](../../scripts/mlir/scalar/test_bench.py) change
the emitted MLIR and relink each variant. With `ab=`, replacing the
loop test with equality returns 3. Searching for `b` returns 1.
A call to `putchar` writes `X` and preserves the correct status of 2.
The check before timing requires the expected status and empty stdout
and stderr, so it rejects all three variants.

## Reproduce the comparison

Use an arm64 Mac with Apple Clang and [LLVM and MLIR 21.1.8](0900-checked-mask-mlir.md#how-to-check-the-translation)
on `PATH`. Set `ALUNAN` to the absolute path of the release compiler.
Start at the repository root with a fresh output directory.

```sh
(
    set -e
    dir=scripts/mlir/scalar
    export HOME="$PWD/$dir/.verify" TMPDIR="$PWD/$dir/.verify/tmp"
    export CLANG_MODULE_CACHE_PATH="$HOME/modules" XDG_CACHE_HOME="$HOME/cache"
    mkdir -p "$TMPDIR"
    python3 -B "$dir/test_lower.py"
    python3 -B "$dir/test_bench.py"
    python3 -B "$dir/bench.py" "$dir/.verify/paired" --pairs 6
    cd "$dir/.verify/paired/indexed-scan"
    cat checked.dump
    rg 'load i8|icmp ult|DILocation|strlen' mask.ll
    llvm-objdump -dr --line-numbers c.o mask.o
    llvm-dwarfdump --verify mask.o
)
```

The [driver](../../scripts/mlir/scalar/bench.py) runs the interpreter
with an empty `PATH`. It compiles generated C and lowers the checked
graph from the same file. The [object builder](../../scripts/mlir/object.py)
verifies each MLIR pass and checks LLVM IR before and after optimization.
Only `mask.o` enters the MLIR link. A failed stage stops the run.

## What survives optimization?

At `8d01db70` all three engines matched the 31 earlier inputs and 17
new ones. The scan cases include missing and empty arguments, repeated
delimiters, high bytes, matches at offsets 254, 255 and 256, and
unsuccessful searches up to 4,096 bytes. An interpreter run that
imported `core::bytes::find` also matched all 17 answers. A separate
untimed check moved a single `=` through all 257 positions in a
257-byte argument. It used `ff` before the delimiter and `80` after
it. All three engines agreed with the expected status at each position.

In LLVM IR the unsigned guard points to line 3, column 11, the byte
load to line 4, column 12 and the increment to line 5, column 9.
All 11 MLIR objects passed DWARF verification. The optimized line
table still identifies those three lines in the standalone file.

Both optimized objects call `strlen` once before the loop. Even a match
at offset zero pays for finding the terminator. After the empty check,
both loops use `ldrb` with a register index, compare the byte with 61
and branch on a match. Otherwise they increment the index, compare it
with the saved length and branch back if the two differ.

## Process and build costs

The [raw report](../../scripts/mlir/scalar/indexed-scan-arm64-macos.json)
records 576 launches. Each of the 48 inputs ran in six pairs of fresh
processes. C went first in the first pair and the order alternated.
The driver checked every timed result again. The release compiler
used the sources at `ef229816` with default proofs. Apple Clang 21.0.0
and LLVM 21.1.8 targeted `arm64-apple-macosx11.0.0` at `-O2`.
The M5 Max ran macOS 27.0.1 with 18 logical CPUs. Its one-minute
load average was 14.80 before sampling.

The table covers the 102 scan launches per backend. Times are in
milliseconds. The 95th percentile uses linear interpolation.

| Backend | Median wall | Wall range | Wall p95 | Median child CPU |
| --- | ---: | ---: | ---: | ---: |
| C | 7.44 | 3.81 to 71.17 | 24.87 | 2.11 |
| MLIR | 7.68 | 4.15 to 85.32 | 29.97 | 2.08 |

The spread exceeds the median gap. Startup, output capture and exit
are part of each sample. This run cannot resolve a difference in scan
speed or predict task runner performance.

| Backend | Build ms | Object bytes | Linked bytes |
| --- | ---: | ---: | ---: |
| C | 150 | 640 | 49,952 |
| MLIR | 1,093 | 2,200 | 50,296 |

Build time sums one run of each top-level stage for the scan.
Python lowering took 269 ms. The MLIR object driver took 717 ms
including inspection. DWARF verification took 37 ms. Only the MLIR
object includes debug information. Filesystem caches were uncontrolled.
The driver did not measure allocations or peak memory. The default
backend stays unchanged.
