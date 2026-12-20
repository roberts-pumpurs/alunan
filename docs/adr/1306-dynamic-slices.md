# 1306. Prove variable byte ranges before MLIR scans

## Can a colon in the value count as part of the name?

```sh
rg -n 'fn checkName|let name = &value|let entry = &data' examples/task-command/src/lib.alu
rg -n 'fn find|let end|end >|let name|let at' src/library/find.alu scripts/mlir/scalar/fixtures/dynamic-slices.alu
```

[checkName](../../examples/task-command/src/lib.alu) takes the bytes
before the first `=` and compares them with earlier names. The
[standalone program](../../scripts/mlir/scalar/fixtures/dynamic-slices.alu)
searches that prefix for `:` so the result exposes the end of the view.
For `KEY=value:later`, the first search returns 3. The second search
sees only `KEY` and returns its length, 3. For `KE:Y=value` it returns 2.
Without `=`, the entire argument is the name. An initial `=` gives an
empty name. The fixture omits the entry parser and duplicate check.

The [library function](../../src/library/find.alu) promises
`n <= data.len()`. I checked a standalone copy with that refinement.
The dump gives the result type as `usize` and omits the promise.
Removing the refinement alone makes Alunan reject the slice. The
fixture uses a plain `usize` result and checks `end > value.len()`.
This costs a comparison but exposes the proof in the graph. The
reader assumes nothing about a function named `find`.

## Which paths justify the slice?

```sh
rg -n 'order|verify_indices|arith.subi|llvm.getelementptr' scripts/mlir/scalar/lower.py
rg -n 'dynamic_slice|variable_endpoints' scripts/mlir/scalar/test*.py
```

Follow the comparison, its branch and both operands in
[verify_indices](../../scripts/mlir/scalar/lower.py). The false edge
of `a > b` or the true edge of `a <= b` proves `a <= b` for those
`usize` values. Overwriting an operand invalidates its fact.
A join retains only facts common to every incoming edge. A weaker
incoming proof forces another check of the successor.

The reader checks `start <= end` separately from `end <= base.len()`.
Zero is a valid lower bound for any unsigned end. A length must
belong to the same view. Equal endpoints permit an empty slice.
A byte load still needs a strict bound. The reader can reject safe
programs that require transitive reasoning or a callee's refinement.

The [existing representation](1305-borrowed-slices.md) passes
`base + start` and `end - start` to the second call. The extra `u8`
parameter lets both calls use the same loop. Follow the two call
sites to distinguish them in the source. Both optimized MLIR loads
map to line 4. Both backends call `strlen` once, compare bytes with
61 in the first loop and 58 in the second, and stop the second loop
at the first result. The experiment trusts the checked graph,
argument lifetime, arm64 macOS ABI and LLVM.

The reader tests substitute another view's length, reverse the
endpoints and redirect guard failures to the success path. The
[linked test](../../scripts/mlir/scalar/test_bench.py) leaves the guard
intact but substitutes the argument length for the runtime end.
The verifier rejects 9 instead of 3 for `KEY=value:later` before timing.

## Reproduce the comparison

Use an arm64 Mac with Apple Clang and LLVM and MLIR 21.1.8 on
`PATH`. Set `ALUNAN` to the absolute path of the release compiler.
Run at the repository root with a fresh output directory.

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
    cd target/w11/paired/dynamic-slices
    rg 'slice |call find' checked.dump
    rg 'strlen|getelementptr|subi|call @alunan_find' scalar.mlir
    llvm-dwarfdump --verify mask.o
    llvm-objdump -dr --line-numbers c.o mask.o
)
```

At `9f6f3aa86204ec79ce06f8b8c6eb54039bf49507`, the interpreter,
optimized generated C and MLIR agreed on the 61 earlier inputs and
13 new ones. All 14 MLIR objects passed DWARF verification.
An extra untimed check used the lengths of two arguments as start
and end. All three engines agreed for all 64 pairs in 0 through 7
on the six bytes `:A\xff:B:`. The helper returned 100 for reversed
ranges, 101 for an excessive end and otherwise the first colon
offset or the length of the slice.

## Process and build costs

The [raw report](../../scripts/mlir/scalar/dynamic-slices-arm64-macos.json)
records six pairs per input, 888 launches in total. C ran first in
the first pair and the order alternated. The driver checked status
and both streams before timing and on each launch. Both builds used
`-O2` for `arm64-apple-macosx11.0.0` with default Alunan proofs.
Apple Clang 21.0.0 build 2100.5.3.3 compiled the generated C.
The M5 Max ran macOS 27.0.1 with 18 logical CPUs and a one-minute
load average of 13.35.

Each row covers 78 launches of the new program. Times are milliseconds.
The 95th percentile uses linear interpolation.

| Backend | Median wall | Wall range | Wall p95 | Median child CPU |
| --- | ---: | ---: | ---: | ---: |
| C | 3.40 | 2.31 to 7.77 | 6.09 | 1.61 |
| MLIR | 3.19 | 2.25 to 7.87 | 5.98 | 1.60 |

Even the constant `exit-0` program took median wall times of 2.79 ms
for C and 2.99 ms for MLIR. Startup, output capture and exit cost
enough to obscure any difference in scan speed.

One build took 61 ms for C and 283 ms for MLIR. Both spent about
5 ms on the dump and 27 ms on the link. Clang compiled C in 29 ms.
Python lowering took 52 ms. The MLIR object driver took 182 ms
across separate tools for conversion, translation, optimization,
code generation and inspection. DWARF verification added 17 ms.
Only MLIR included debug information. The linked binaries were
49,952 bytes for C and 50,264 bytes for MLIR. Filesystem caches
were uncontrolled. The driver omits allocation and peak memory data.
