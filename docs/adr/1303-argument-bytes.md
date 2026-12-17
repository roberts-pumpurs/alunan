# 1303. Read guarded argument bytes through MLIR

## Why does search reject a glob that starts with `!`?

```sh
rg -n 'globIndex|value\[0\]|supportedGlob' examples/search/src/flags.alu
(cd examples/search && "$ALUNAN" dump-ir --locked --bin recursive) |
    rg 'flags.alu:4[678]:'
```

Follow `globIndex` in [flags](../../examples/search/src/flags.alu).
The `-g` branch saves the position of the next argument. Line 46
loads that argument. Line 47 rejects an empty value before reading
byte zero. A first byte of 33 also returns `FlagError.Glob`. Only
the remaining values reach `supportedGlob`.

The [standalone program](../../scripts/mlir/scalar/fixtures/argument-bytes.alu)
takes the glob value as its first user argument. It splits the two
tests into separate returns so a wrong branch changes the status.
A final unsigned comparison distinguishes high bytes.

| Input | Status |
| --- | ---: |
| No user argument | 11 |
| Empty first argument | 12 |
| First byte is `!` | 13 |
| Any other first byte through 126 | 14 |
| First byte above 126 | 15 |

This isolates two predicates from the search command. The experiment
omits option parsing, the variable index, the rest of the glob check
and the error enum. The standalone source can drift from search.
Compare the length test and the `u8` comparison in both checked dumps
when the option changes. Debug locations point into the standalone
file.

## Where do the bytes come from?

```sh
rg -n 'let argv =|chain\(opts.args' src/adr_0058_tooling_defaults.rs
rg -n 'Arguments.*argc|static Bytes argument|strlen\(argv' src/adr_0039_native_backend
```

The interpreter puts the source path before the raw argument bytes.
Native programs receive the executable name in slot zero. Both count
that slot, but the fixture reads only slot one. The C helper borrows
the argument and uses `strlen` to count bytes before the terminator.
An empty argument occupies a slot. An embedded NUL cannot be passed
as part of a process argument.

The count guard needs at least two slots. Changing `argv.len() < 2`
to `argv.len() < 1` makes `dump-ir` reject `argv[1]`. Changing
`value[0]` to `value[1]` also fails. The nonempty branch guarantees
only one byte.

## Decision

```sh
rg -n 'has_index|verify_indices|false_bounds|llvm.getelementptr|llvm.load|strlen' scripts/mlir/scalar/lower.py
```

Keep the [version 1 graph and target checks](../../scripts/mlir/checked_ir.py).
The [reader](../../scripts/mlir/scalar/lower.py) gets the filename
for locations. It reads instructions, types and branches from the
checked dump. Only an indexed entry needs the argument pointer
alongside the 32-bit count. The [count-only ABI](1301-runtime-arguments.md)
stays unchanged.

For indexed functions, require forward edges and one definition per
local. On the false edge of `x.len() < n`, record a minimum length of
`n` for `x`. On the false edge of `x.len() == 0`, record one.
At a join keep the smallest bound that holds on every incoming edge.
Require a constant `usize` index strictly below that bound. The reader
can reject safe programs that use another guard, a loop or a variable
index. This lets it check the bounds in one forward pass
without inserting another bounds test in the executable.

The element type determines the address calculation. Indexing the
argument list loads a pointer. Indexing that argument loads an
`i8`. Ordered byte comparisons use unsigned predicates. The pointer
alone represents `Bytes` here because every such value comes from a
NUL-terminated argument. Its length comes from `strlen`. This layout
would lose the end of a general slice.

The [reader tests](../../scripts/mlir/scalar/test_lower.py) also load
the second byte of the second user argument under stronger guards.
They reject a guard bypass, an index equal to the guaranteed length,
a length check on a different argument and a redefined local.
The [linked test](../../scripts/mlir/scalar/test_bench.py) changes
the `i8` equality to inequality in MLIR. The program still links.
For `!` it returns 14 instead of 13. The same verifier that precedes
sampling rejects it.

## Reproduce the comparison

Use an arm64 Mac with Apple Clang and [LLVM and MLIR 21.1.8](0900-checked-mask-mlir.md#how-to-check-the-translation)
on `PATH`. Set `ALUNAN` to the absolute path of the compiler.
Run at the repository root with a fresh output directory.

```sh
(
    set -e
    dir=scripts/mlir/scalar
    export HOME="$PWD/$dir/.local" TMPDIR="$PWD/$dir/.local/tmp"
    export CLANG_MODULE_CACHE_PATH="$HOME/modules" XDG_CACHE_HOME="$HOME/cache"
    mkdir -p "$TMPDIR"
    python3 -B "$dir/test_lower.py"
    python3 -B "$dir/test_bench.py"
    python3 -B "$dir/bench.py" "$dir/.local/paired" --pairs 6
    cd "$dir/.local/paired/argument-bytes"
    rg 'load|icmp|DILocation' mask.ll
    llvm-objdump -d --line-numbers c.o mask.o
    llvm-dwarfdump --verify mask.o
)
```

The [driver](../../scripts/mlir/scalar/bench.py) runs the interpreter
with an empty `PATH`. It builds optimized C and MLIR separately from
the same standalone file. Before timing any input, it checks each
engine's status and requires both output streams to be empty.
Each timed launch repeats those checks.

Version 3 of the report encodes each user argument in hexadecimal.
An empty string in `argv_hex` means an empty argument. When the field
is absent, pass `x` exactly `user_args` times. This keeps the
[count cases](1301-runtime-arguments.md) compact and preserves raw
bytes such as `ff` without a text conversion.

## What survives optimization?

At `40331e22`, the interpreter, generated C and MLIR agreed on all
31 inputs. The 12 new inputs include `!a` and `a!`, the same bytes
split across two arguments in both orders, and single bytes `7e`,
`7f`, `80` and `ff`. A separate untimed run checked each of the 255
nonzero bytes as the only user argument in all three engines.

Before optimization, LLVM IR locates the pointer load at line 3,
column 17, the length call at 4:8 and the byte loads at 5:8 and 6:8.
At `-O2` both objects have the same 17 instructions in `main`.
After testing the count, `ldr` reads the pointer eight bytes past
the start of the argument list. A single `ldrb` replaces the length
call and both byte loads. A zero byte here is the terminator of an
empty argument. The remaining comparisons test 33 and 126.

All ten MLIR objects passed `llvm-dwarfdump --verify`. The optimized
line table attributes the shared byte load and the comparison with 33
to line 4. Line 5 has no separate breakpoint. The comparison with 126
still points to line 6. These checks rely on the process ABI, the
terminator and LLVM's transformations. They give no general proof of
memory safety.

## Process and build costs

The [paired report](../../scripts/mlir/scalar/argument-bytes-arm64-macos.json)
records six pairs per input, 372 timed launches in all. C ran first in
the first pair and the order alternated. The run used the debug Alunan
compiler for `daf2bd8b`, default proofs, Apple Clang 21.0.0 and LLVM
21.1.8. Both paths targeted `arm64-apple-macosx11.0.0` at `-O2`.
The M5 Max ran macOS 27.0.1 with 18 logical CPUs. Its one-minute
load average was 19.49 before sampling.

The table covers the 72 launches per backend for the new program.
Times are milliseconds. The 95th percentile uses linear interpolation.

| Backend | Median wall | Wall range | Wall p95 | Median child CPU |
| --- | ---: | ---: | ---: | ---: |
| C | 4.53 | 3.25 to 10.17 | 6.32 | 2.31 |
| MLIR | 4.55 | 3.30 to 12.20 | 6.26 | 2.33 |

Process startup, output capture and exit are part of every sample.
The variation exceeds the median gap. These measurements cannot
resolve the cost of the byte read or predict search throughput.

| Backend | Build ms | Object bytes | Linked bytes |
| --- | ---: | ---: | ---: |
| C | 105 | 576 | 16,784 |
| MLIR | 458 | 2,024 | 17,128 |

Build time sums one run of each top-level stage. The MLIR object
driver took 307 ms including inspection. DWARF verification took
another 29 ms. The MLIR object includes line tables and absolute
paths. C compiled without debug information. Filesystem caches were
uncontrolled. The driver did not measure allocations or peak memory.
The default backend stays unchanged.
