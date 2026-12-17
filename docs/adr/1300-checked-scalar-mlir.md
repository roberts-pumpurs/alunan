# 1300. Lower checked scalar branches and calls through MLIR

This [Wave 11](../post-wave-6.md#wave-11-switch-supported-targets-to-mlir)
subset targets arm64 macOS. The normal compiler still emits C.

## What does the task runner do with status 256?

```sh
rg -n 'firstFailure|exitStatus|toInt' examples/tasks/src/{lib,bin/cached}.alu
rg -n 'Conversion::ToInt' src/adr_0061_constraint_checking.rs
rg -n 'status >= 0' src/adr_0039_native_backend/mod.rs
```

Follow `firstFailure` in the [cached runner](../../examples/tasks/src/bin/cached.alu)
to [exitStatus](../../examples/tasks/src/lib.alu). The helper returns
2 for 256. For 255 it returns the original value. The
[checker](0414-checked-int-conversion.md) proves that `toInt` only runs
when the value fits. Removing the guard makes `dump-ir` fail before
the backend sees the program.

The process entry point also maps invalid results to 2. Observing
status 2 alone cannot distinguish a correct helper from one that
returns 256 directly. For 256 and 2⁶³, the test caller compares
the result with 2 before returning. A mismatch produces status 41.

## Decision

Use the [checked graph](0036-compiler-architecture.md) for the entire
standalone program. The [driver](../../scripts/mlir/scalar/bench.py)
takes the helper from the application source. It adds a scalar caller,
then runs the interpreter, `dump-c` and `dump-ir` on the same file.
This covers the helper in isolation. It omits process launch, scheduling
and cancellation in the caller.

To compare the original call sites and helper with the standalone graph,
run these commands at the repository root with `ALUNAN` set to an
absolute compiler path.

```sh
(cd examples/tasks && "$ALUNAN" dump-ir --locked --bin cached) |
    rg 'call .*exitStatus|^fn .*exitStatus' -A12
```

At `f3a3cef1`, the package adds a module prefix and changes the function
number and source locations. The helper has the same instructions and
exits. The [dump](../../src/adr_0036_compiler_architecture/dump.rs)
uses local numbers within a function. To follow a join, find every
assignment to the returned local and read the jumps after those
assignments. A block label alone does not list its incoming values.

The [lowerer](../../scripts/mlir/scalar/lower.py) consumes the compiler's
text output. This keeps the translation inspectable without adding a
second compiler interface. It also ties the reader to the spelling of
the dump. A standalone location supplies a line and column. The driver
supplies the filename. A diagnostic for the extracted helper points into
the generated input, so follow the source search above to find the
original declaration.

At `6020f728`, the same source produced identical dumps for arm64
macOS and 32-bit WASI. A saved graph could lose the word width used
to check a conversion. The [command](../../src/adr_0058_tooling_defaults.rs)
now starts each root with the format version, target and word width.
For this backend the first line must be
`alunan-ir 1 target aarch64-apple-darwin word-bits 64`.

Both lowerers [check the header](../../scripts/mlir/checked_ir.py)
before translating any operations. They reject missing headers, a second
root, 32-bit WASI and even 64-bit Linux. The [object driver](../../scripts/mlir/object.py)
uses the macOS ABI. Regenerate older dumps from source. The header records
the compiler's selection. Anyone editing the graph can also edit its
header, so only use dumps from a trusted check.

## Translation rules

Search for the mapping and the code that passes values to a join.

```sh
rg -n 'block_arguments|PREDICATES|arith.cmpi|func.call|cf.br|cond_br' scripts/mlir/scalar/lower.py
rg -n 'fn choose|let n|choose\(' scripts/mlir/scalar/fixtures/choose.alu
```

- Keep the source types until selecting each operation. Both `Int` and
  `usize` use `i64`. Order comparisons use signed predicates for `Int`
  and unsigned predicates for `usize`. A `Bool` uses `i1`. Copies and
  checked `toInt` preserve the bits and carry a source location.
- Resolve ordinary calls by name and function number. Check argument
  and result types. Give each function internal LLVM linkage. Only the
  process entry point is public. It calls `fn main() -> Int` once,
  tests the result as unsigned against 255 and returns a 32-bit status.
  The unsigned test also excludes negative results. [ADR 1301](1301-runtime-arguments.md)
  extends this entry point to pass the runtime argument count.
- Compute the locals a block reads before assigning them. Include
  reads in its successors and repeat until the sets stop changing.
  Each incoming edge passes the current values in the same local order.
  In [choose](../../scripts/mlir/scalar/fixtures/choose.alu), both arms
  assign `v4`. The two jumps supply different values to block `b3`.
  The LLVM translation uses a `phi` for the join.
- Omit an unreachable empty block ending in `return ()` after both
  arms return. Reject a reachable unit return, other dead blocks,
  missing definitions, incompatible edges and unrecognized instructions.
  For example, `fn main() -> Int { toInt(1 + 2) }` checks, but the
  lowerer rejects the addition and emits no module.

The subset excludes memory, host operations, providers, cleanup and
suspension. The driver stops on failure. It never substitutes C for
an unsupported graph. Lean export still rejects numeric conversions.
These checks provide examples of agreement, without a general proof
of the translation.

## Reproduce the comparison

Use an arm64 Mac with Xcode, the Alunan compiler for the measured
revision and the [pinned MLIR and LLVM 21.1.8 tools](0900-checked-mask-mlir.md#how-to-check-the-translation)
on `PATH`. Set `ALUNAN` to an absolute path. Use a fresh output directory.

```sh
(
    set -e
    export HOME="$PWD/target/scalar-home" TMPDIR="$PWD/target/scalar-tmp"
    mkdir -p "$HOME" "$TMPDIR"
    python3 -B scripts/mlir/scalar/test_lower.py
    python3 -B scripts/mlir/scalar/test_bench.py
    python3 -B scripts/mlir/scalar/bench.py target/scalar
)
```

Open `target/scalar/choose-negative/checked.dump` and compare
`scalar.mlir` in the same directory. The [object builder](../../scripts/mlir/object.py)
retains its original filenames. Here `mask.o` contains the scalar
program. Inspect `mask.ll` before optimization and `mask.asm` after it.
The MLIR executable links only the object from that pipeline.
The C executable links the separate object built from `dump-c`.

To add a workload, add a standalone source or extract another
application helper in `cases`. Yield a unique directory name, the
program text and its expected exit status. Choose inputs that
distinguish the two edges. Add a case that changes the result.
For a new operation, first check its spelling in a real dump and
add a rejection test for an invalid use. Extend the lowerer and run
the same driver. Programs with output need a byte comparison for
each stream in place of the current empty-stream checks.

## Results on arm64 macOS

All three engines returned 0, 255, 2 and 2 for the four task inputs
0, 255, 256 and 2⁶³. The signed program returned 6 for 7 and 3 for
negative one. Changing the second arm to 9 changed the result to 9.
All streams were empty. The [comparison tests](../../scripts/mlir/scalar/test_bench.py)
changed `ule` to `sle` in the helper. The verifier accepted the module.
The linked program returned 41 for 2⁶³ and the comparison rejected it.

The [graph tests](../../scripts/mlir/scalar/test_lower.py) also cover
29 malformed or unsupported variants. Before optimization,
`choose-negative/mask.ll` locates the signed comparison at line 2,
column 21 and the call at line 6, column 20. After optimization only
the wrapper remains, at line 6. `llvm-dwarfdump --verify` passed on all
seven MLIR objects.

The [raw pairs and build commands](../../scripts/mlir/scalar/paired-arm64-macos.json)
use the driver at `6ee7a176` and the debug Alunan compiler for
`f3a3cef1`. Apple Clang 21.0.0 and LLVM 21.1.8 targeted
`arm64-apple-macosx11.0.0` at `-O2`. The M5 Max ran macOS 27.0.1
with 18 logical CPUs. Its one-minute load average was 48.96.

Each case ran six pairs after all three outputs matched. The first
backend alternated each round. The driver rechecked every launch.
The table pools 42 launches per backend. Times are milliseconds.
The 95th percentile uses linear interpolation between sorted samples.

| Backend | Median wall | Wall range | Wall p95 | Median child CPU | Object bytes | Linked bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Generated C | 6.85 | 4.22 to 113.25 | 22.64 | 2.83 | 512 | 16,784 |
| MLIR | 6.76 | 4.14 to 96.49 | 24.55 | 2.78 | 1,648 to 1,680 | 17,064 to 17,096 |

No runtime advantage is measurable here. In all 14 objects the code
sets `w0` and returns. These timings include startup, output capture
and exit. They cannot measure branch throughput or task execution.
The MLIR objects include line tables and absolute paths. Clang compiled
the generated C without debug information.

Each input had one build per backend, C first. Median elapsed time
across the seven inputs was 192 ms for C and 1,081 ms for MLIR.
The MLIR object builder alone took a median 754 ms. That includes
starting the tools, converting dialects, translating, optimizing,
writing the object and inspecting it. The report lists each step
inside that total. The run used default proof settings and did not
control filesystem caches or measure peak memory. It establishes
neither release build costs nor a basis for switching targets.
