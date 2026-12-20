# LLVM and MLIR in Alunan

## Direct LLVM objects

Follow the [build instructions](../../README.md#compile-with-llvm-or-mlir)
to set `ALUNAN`. Use a new directory for the benchmark.

```sh
python3 -B scripts/mlir/examples.py --backend llvm
python3 -B scripts/mlir/scalar/test_stdio.py LLVM
python3 -B scripts/mlir/scalar/bench_stdio.py --llvm target/llvm-pairs
(cd examples/weather && python3 -B verify.py "$ALUNAN" --backend llvm)
```

The [direct backend](../../docs/adr/1307-llvm-objects.md) emits LLVM IR
from the checked graph. The stream tests also build a program with
only the LLVM tools and a restricted SDK and linker wrapper on PATH.
Removing `llc` must fail the next build and leave the old executable intact.

At `73dd0ee4`, both C and LLVM built 75 arm64 macOS programs and four
Thumb images. Both rejected the invalid HTTP supervision probe.
The weather verifier runs the firmware under emulation.

The [raw samples](llvm-arm64-macos.json) record the compiler and binary
hashes, inputs, outputs and ten alternating pairs per workload on an
Apple M5 Max. The table gives median elapsed milliseconds per process
for each 8 MiB input. The C build used Apple Clang 21.0.0.

| Program | C | LLVM 23.1.8 |
| --- | ---: | ---: |
| grep | 11.89 | 12.30 |
| line | 11.98 | 11.54 |
| stream | 11.74 | 11.74 |
| capture | 15.65 | 14.91 |

The sample ranges overlap on every row. The other five workloads
took under 2.5 ms at the median, including process startup. Each
program had one fresh build per backend, C first. Across nine programs
the median build took 389 ms with C and 329 ms with LLVM. Filesystem
caches and build order limit what we can infer from those times.

## Alunan MLIR

Follow the [build instructions](../../README.md#compile-with-llvm-or-mlir)
to set `ALUNAN`. The development shell builds `alunan-opt`. To build
it separately, set `MLIR_DIR` and `LLVM_DIR` to the directories containing
`MLIRConfig.cmake` and `LLVMConfig.cmake` from the same 23.1.8 build.

```sh
cmake -S src/adr_0039_native_backend/mlir -B target/alunan-opt -G Ninja \
  -DCMAKE_BUILD_TYPE=Release -DMLIR_DIR="$MLIR_DIR" -DLLVM_DIR="$LLVM_DIR"
cmake --build target/alunan-opt
export PATH="$PWD/target/alunan-opt:$PATH"
```

Which reads in the name scan need a bounds check? Look for
`alunan.slice` and `alunan.byte` in the first dump. Follow the length
of the slice into the loop in `find`. [ADR 1308](../../docs/adr/1308-alunan-mlir.md)
explains how the checker justifies the load and how the
[optimizer](../../src/adr_0039_native_backend/mlir/opt.cpp) lowers it.

```sh
"$ALUNAN" dump-mlir scripts/mlir/scalar/fixtures/dynamic-slices.alu > target/scan.mlir
alunan-opt --alunan-to-llvm --mlir-print-debuginfo target/scan.mlir -o target/scan-lowered.mlir
mlir-translate --mlir-to-llvmir target/scan-lowered.mlir -o target/scan.ll
opt -passes=verify -disable-output target/scan.ll
```

These commands produce the application module. Use `build --backend mlir`
to link the launcher and runtime, optimize the complete module and
generate a native executable. This backend supports arm64 macOS and the
Thumb weather board. Linux and WASI builds still require the C backend.

### Compare C and MLIR

```sh
python3 -B scripts/mlir/examples.py --backend mlir
python3 -B scripts/mlir/test_dialect.py
python3 -B scripts/mlir/scalar/test_stdio.py Compiler LLVM
python3 -B scripts/mlir/scalar/bench_stdio.py --compiler target/dialect-pairs
(cd examples/weather && python3 -B verify.py "$ALUNAN" --backend mlir)
```

The example comparison builds each package binary under `--locked`.
Rust packages require their pinned rustup toolchains and cached crates
under `~/.cache/alunan/cargo-v1`. The script copies the registry into
a private home and runs offline. It does not launch servers.
The weather verifier uses pyelftools 0.32 and Unicorn 2.1.4.

At revision `020a63c5`, both backends built 75 arm64 macOS programs
and four Thumb images. Both rejected `issue-http/probes/serve-tool.alu`
because a worker cannot supervise a child. The stream tests compare
output and exit codes for failed I/O, high bytes, long lines and
scheduler events. The dialect tests check bounds, branch elimination
and object line tables.

Use a new benchmark directory. The [raw samples](dialect-arm64-macos.json)
record hashes and ten alternating pairs per workload. The benchmark
checks each run's output and status. The table shows median process
time in milliseconds on an M5 Max for the four 8 MiB inputs.
The C build used Apple Clang 21.0.0.

| Program | C | MLIR 23.1.8 |
| --- | ---: | ---: |
| grep | 11.12 | 11.40 |
| line | 11.74 | 12.12 |
| stream | 10.90 | 10.90 |
| capture | 14.75 | 14.41 |

The sample ranges overlap on every row. The other five workloads
took under 2.5 ms at the median, including process startup. Across
nine programs the median build took 418 ms with C and 344 ms with
MLIR. Each program had one build per backend, C first. Filesystem
caches and build order limit the comparison. The [earlier measurements](compiler-arm64-macos.json)
cover the previous backend that translated application functions to C.

## Earlier mask and scalar experiments

Which loop did the C and MLIR mask benchmarks time? The C adapter calls
`xorCycle` from [the masking fixture](../masking/mask.alu). MLIR specializes
the four-byte call in [the codec test](../../tests/library/codecs.alu).
[The driver](compare.py) compares both checked definitions, including
the source locations. It ignores the function number because each
program assigns its own. A change to the loop stops the comparison.

Use arm64 macOS, the [pinned LLVM and MLIR tools](../../docs/adr/0900-checked-mask-mlir.md#how-to-check-the-translation)
and Apple Clang. Run from the repository root with a release compiler
built from the same checkout. Pick a fresh output directory for each run.

```sh
export ALUNAN="$PWD/target/release/alunan"
python3 -B scripts/mlir/compare.py target/paired
python3 -B scripts/mlir/test_lower.py < target/paired/kernel/checked.dump
```

Read the final verification line before comparing timings. It confirms
that both reports name the same Git commit and compiler digest and that
the mask benchmark used the freshly built object. A failed run can leave
partial files. The driver records the current commit. It cannot detect
every local edit or tell which sources produced a supplied compiler.

| File under the output directory | What to compare |
| --- | --- |
| `kernel/checked.dump` and `caller.dump` | Search for `fn zzAluLib_core_bytes_xorCycle` and follow the loop to its byte store. |
| `build.jsonl` and `check.jsonl` | Mask lowering and object costs, followed separately by the reference checks and the wrong-phase case. |
| `mask/results.json` | Payload rates on one hot buffer for generated C, scalar C, specialized C and MLIR. The link measurements exclude the separate MLIR build. |
| `scalar/report.json` | Interpreter results, C and MLIR builds, image sizes and alternating process timings per input. The object driver includes its nested steps. Count them only once. |

The [mask checks](../../docs/adr/0801-websocket-mask.md) compare payload bytes
before timing. The [scalar checks](../../docs/adr/1304-indexed-scan.md) compare
exit status and both streams. Scalar times include process startup. Mask
rates exclude it. Neither measures WebSocket traffic or a complete task run.
