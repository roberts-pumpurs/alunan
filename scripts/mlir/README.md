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

## MLIR EmitC backend

Which code decides whether `grep` releases the buffer after a failed write?
Run these commands from the repository root in `nix develop`.

```sh
cargo build --release --locked
export ALUNAN="$PWD/target/release/alunan"
"$ALUNAN" dump-ir examples/grep.alu > target/grep.ir
"$ALUNAN" dump-mlir examples/grep.alu > target/grep.mlir
rg -n 'fn search|try |Buffer.free' target/grep.ir
rg -n 'emitc.func|cf.cond_br|release\(' target/grep.mlir
mlir-translate --mlir-to-cpp --declare-variables-at-top target/grep.mlir > target/functions.c
```

Find the function number for `search` in the checked graph. Follow its
error edge to the cleanup block. In the corresponding MLIR function,
`cf.cond_br` sends success through a block that extracts the payload.
Failure skips that block. Follow the failure edge to the call to `release`.
The module contains application functions. Their prototypes, runtime types,
host providers and launcher come from the compiler during linking.

The [driver](../../src/adr_0058_tooling_defaults.rs) passes the checked
program to [native generation](../../src/adr_0039_native_backend/mod.rs).
Search for `fn generate` and `host_adapter`. The two backends share
target layouts and the code that binds services, Rust imports and grants.
The [MLIR emitter](../../src/adr_0039_native_backend/emitc.rs) consumes
the typed bodies after proof erasure. It never reparses the printed graph.
Alunan has already proved index bounds and slice ordering for those bodies.

The emitter uses [EmitC](https://mlir.llvm.org/docs/Dialects/EmitC/)
and [control flow](https://mlir.llvm.org/docs/Dialects/ControlFlowDialect/).
Direct calls carry parameter and return types. Scalar operations distinguish
unsigned widths, signed values and target-sized indices. Handlers can write
through captures, so loads read the current value of a slot. The indexed
address at zero represents a single slot. LLVM 23.1.8's C translator
cannot emit a standalone dereference with declarations at the top of
a multi-block function.

Many instructions still use `emitc.verbatim` for the shared C operations,
including aggregate construction, byte views and indirect handler calls.
MLIR cannot inspect the reads and writes inside those strings. Clang or
Zig performs the final optimization. The older [direct LLVM
experiment](scalar/README.md) supports a smaller subset. A missing or
failing translator stops an MLIR build before the compiler replaces
the destination.

## Compare C and MLIR EmitC

```sh
python3 -B scripts/mlir/examples.py --list
python3 -B scripts/mlir/examples.py
python3 -B scripts/mlir/scalar/test_stdio.py Compiler
python3 -B scripts/mlir/scalar/bench_stdio.py --compiler target/compiler-pairs
```

The build comparison copies tracked examples to temporary directories,
selects each package binary under `--locked` and uses Thumb for the four
firmware roots. It expects both compilers to reject the HTTP supervision
probe. Rust packages require their pinned rustup toolchains and cached
crates under `~/.cache/alunan/cargo-v1`. The script copies the registry
into a private home and runs offline. It does not launch servers.

The behavior tests compare streams and exit codes, including failed I/O,
high bytes, long lines and scheduler events. The arm64 macOS benchmark
builds each backend once with a fresh home, then verifies each timed run.
Use a new output directory. Environment load and filesystem caches can
affect both timings.

### Results on arm64 macOS

At revision `f8650697`, both backends built 75 macOS programs,
including 13 Rust bridge callers, and four Thumb firmware images.
Both rejected `issue-http/probes/serve-tool.alu` because a worker
cannot supervise a child. This covers all 80 entries in the inventory.
The comparison checks compilation and the expected diagnostic. It
does not establish the behavior of every program on every host.

The example sweep used the LLVM 23.1.8 translation driver with only
the EmitC translation registered. The [paired measurements](compiler-arm64-macos.json)
used the full upstream `mlir-translate` built from the same
[release](https://github.com/llvm/llvm-project/releases/tag/llvmorg-23.1.8).
Both paths used Apple Clang 21.0.0 for the final macOS executable.

On an M5 Max, median elapsed milliseconds for ten launches per backend
on 8 MiB of input were as follows.

| Program | C | MLIR EmitC |
| --- | ---: | ---: |
| grep | 11.00 | 11.17 |
| line | 10.81 | 11.06 |
| stream | 10.83 | 10.87 |
| capture | 14.84 | 14.76 |

The ranges overlapped in all four cases. The other five workloads
produced byte-identical executable pairs. The median of nine build
times was 384 ms for C and 382 ms for MLIR. Each program was built
only once per backend, C first. This cannot establish a build speed
advantage.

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
