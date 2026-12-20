# Direct LLVM lowering for the stream examples

For the integrated compiler and complete example inventory, see the
[direct LLVM backend](../README.md#direct-llvm-objects). The measurements below
cover the separate Python driver.

Run from the repository root on arm64 macOS. Set `ALUNAN` to an absolute
path to the release compiler. Put LLVM and MLIR 21.1.8 on PATH with Apple
clang. The output directories must be new.

```sh
work=$(mktemp -d)
export HOME="$work" TMPDIR="$work" CLANG_MODULE_CACHE_PATH="$work/modules"
export XDG_CACHE_HOME="$work/cache"
dir=scripts/mlir/scalar
python3 -B "$dir/stdio.py" examples/grep.alu "$work/grep"
printf 'oak\nbark\n' | "$work/grep/program" ark
python3 -B "$dir/stdio.py" examples/task-graph/tests/caller "$work/scheduler"
python3 -B "$dir/test_lower.py"
python3 -B "$dir/test_bench.py"
python3 -B "$dir/test_stdio.py"
python3 -B "$dir/bench_stdio.py" "$work/paired"
```

The first executable prints `bark`. The driver runs the compiler's
`dump-ir` command for this target and uses locked resolution for packages.
It emits MLIR for the application and links the resulting object with
[stdio.c](stdio.c), which adapts the native runtime for argument access,
buffers, allocation and stream I/O. Only the comparison harness asks for
generated C. Unsupported operations stop the build.

## Where the bounds come from

Can the inner comparison in `grep` read past the line? Search
`rg -n 'fn matches|start <=|start \+ i' examples/grep.alu`. Follow the
short-pattern check and both loop conditions. The start leaves room for
the pattern, and the inner index is strictly below its length.

Search `rg -n 'Op::Slice|Op::Index|Binary::Add|Binary::Sub' src/adr_0041_indexing_and_arithmetic.rs`
for the obligations. The compiler checks them before it erases the proof
instructions. [stdio.py](stdio.py) accepts source and runs that check on
each build. Its saved dump is for inspection. Feeding it an edited graph
would lose the guarantee. The separate [scalar reader](lower.py) accepts
graphs and must establish its own bounds on every incoming edge.

The source driver emits unsigned no-wrap flags for proved `usize` addition,
subtraction and slice lengths. Inspect `mask.ll` for `add nuw` and `sub nuw`.
The digest's `wrappingAdd` uses ordinary addition and a width mask for
narrow values. Overflow with an incorrect flag produces a poison value
under the [LLVM rules](https://releases.llvm.org/21.1.0/docs/LangRef.html#add-instruction).

[Which Alunan proofs can MLIR use?](type-information.md) follows these
facts through LLVM 21.1.8 and explains when aliasing, alignment and
arithmetic attributes would be unsafe.

## Runtime and build cost

Each stream program processed 8 MiB with 256 matching lines. The harness
checked stdout, stderr and status before timing and on every launch.
These are median wall milliseconds from ten alternating pairs on an
Apple M5 Max. Each column pair comes from a separate run.

| Program | C before | MLIR with repeated checks | C after | MLIR using proofs |
| --- | ---: | ---: | ---: | ---: |
| grep | 10.70 | 11.79 | 11.51 | 11.51 |
| line | 11.21 | 11.56 | 11.43 | 11.34 |
| stream | 10.86 | 11.68 | 10.99 | 11.18 |
| capture | 15.29 | 15.81 | 15.85 | 15.32 |

The [first run](stdio-checked-arm64-macos.json) and
[second run](stdio-proven-arm64-macos.json) include process startup,
CPU time, input and output hashes and build times. The C medians also
moved. These runs cannot isolate the effect of each change. The five
locked callers exercise base64, handshake-digest, byte-fields,
search-filters and task-graph. Their short runs include enough startup
time to make throughput comparisons unreliable.

In the second run, one build per program took 66 to 111 ms for C and
279 to 347 ms for MLIR. The latter runs separate tools for two dialect
conversions, translation, optimization, code generation, disassembly
and DWARF verification. Inspect `mlir/object.jsonl` for stage times.
The six stages logged there took 232 ms of the 347 ms grep build.

To see why LLVM kept scalar byte loads in `matches`, run

```sh
opt -mtriple=arm64-apple-macosx11.0.0 '-passes=verify,default<O2>,verify' \
  -pass-remarks-missed=loop-vectorize -pass-remarks-analysis=loop-vectorize \
  -disable-output "$work/grep/mask.ll"
```

LLVM 21 reports potentially faulting early exits at lines 121 and 123.
The proof covers each byte reached by the loop. It gives no permission
to read another vector's worth of bytes at the end of the view.
See the [vectorizer diagnostics](https://llvm.org/docs/Vectorizers.html#diagnostics).
An experiment with `mlir-opt --sroa --mem2reg --canonicalize --cse`
reduced grep's MLIR allocation count from 138 to 41. The ten-launch
wall time ranges overlapped, so the driver leaves promotion to LLVM O2.

## Coverage boundary

At revision `e27664a6`, a search for `^fn main[<(]` in the example
sources found 80 candidate entry points. Nine lowered. The reader
rejected 52, including generic functions, unions, arenas and host
services. The audit skipped 13 Rust bridge candidates and could not
select or check six probes and firmware entries for this target.
These are source counts, not a count of runnable macOS applications.

The integrated backend reads the typed program and host bindings. Search
`rg -n 'before_erasure|::erase' src/adr_0036_compiler_architecture/mod.rs`
for the point where checked bodies still carry proof instructions.
Follow `Operation::Release` in the adjacent `dump.rs` to see which binding
identity disappears. Follow `directory_grant` in
`src/adr_0039_native_backend/entry.rs` for the setup and cleanup required
by filesystem programs. The standalone driver cannot infer those
contracts from a byte view or a printed call index.
