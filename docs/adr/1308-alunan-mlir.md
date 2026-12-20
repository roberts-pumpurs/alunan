# 1308. Lower checked byte views through the Alunan MLIR dialect

## Decision

`alunan build` generates native objects through MLIR by default on arm64 macOS and the
Thumb weather board. The compiler emits application functions in MLIR.
The [Alunan optimizer](../../src/adr_0039_native_backend/mlir/opt.cpp)
lowers them to the LLVM dialect. `mlir-translate` writes LLVM IR.
An unsupported operation, target or missing tool fails the build.

[Direct LLVM](1307-llvm-objects.md) and MLIR share the checked graph,
storage layout, host plan, result tags and calling convention. The
[driver](../../src/adr_0058_tooling_defaults.rs) picks the lowering
before it emits functions. Both link the same launcher, callback
adapters and runtime. Cargo compiles the macOS platform adapters when
building Alunan. No Alunan application passes through a C compiler
on either path. The [macOS release](../../scripts/build-macos.sh) selects
`mlir-only`. Source builds retain C and direct LLVM for comparison.
Linux and WASI still require the C backend to build programs.

## Which reads can fail?

Can the scan in `find` read past the name and match a colon in the value?
Compare [the split](../../scripts/mlir/scalar/fixtures/dynamic-slices.alu)
with [a fallible read](../../tests/programs/checked-offsets.alu).

```sh
git grep -nE 'Op::(Index|Slice|GetByte)|LowerGet|LowerByte|createArithIntRangeOpts' -- \
  src/adr_0039_native_backend/llvm/scalar.rs src/adr_0039_native_backend/mlir/opt.cpp
"$ALUNAN" dump-mlir scripts/mlir/scalar/fixtures/dynamic-slices.alu | grep 'alunan\.'
"$ALUNAN" dump-mlir tests/programs/checked-offsets.alu | grep 'alunan.get'
```

Follow `Op::Slice` to `alunan.slice`. The inputs include the original
length and both offsets. The checker has established that the offsets
are ordered and within the view. Subtracting the start from the end
gives the new length without unsigned wrap. The call to `find` receives
this shorter view. Its loop checks the index against that length.

The [dialect](../../src/adr_0039_native_backend/mlir/Alunan.td)
distinguishes two reads. Both have a memory read effect.

* `alunan.byte` requires proof of a strict bound. It lowers to an address
  calculation and a load.
* `alunan.get` returns the byte and a failure bit. The load stays inside
  the success arm of `scf.if`. An empty view can have a null address.
  On failure the payload is zero and the caller constructs `BoundsError`.

The verifier rejects reversed constant ranges, ends above a known
length and constant indices at or beyond the end. Dynamic proofs belong
to the [Alunan checker](../../src/adr_0041_indexing_and_arithmetic.rs).
Changing a dynamic operand in a dump can invalidate its proof.
The compiler accepts Alunan source as input. A hand-edited MLIR file
cannot establish that it came from a checked program.

## How lowering uses type information

The compiler emits arithmetic at the checked width and chooses signed
or unsigned comparisons from the operand type. Wrapping addition carries
no overflow promise. Checked addition produces an explicit failure bit.
Ordinary calls and branches use `func` and `cf`. Mutual tail calls use
`llvm.call musttail` to preserve the checked stack bound.

The optimizer simplifies operations, splits aggregates and promotes
eligible storage to SSA values. Callback captures can alias their
caller's storage, so the emitter makes no blanket disjointness claim.
After byte operations expand, integer range analysis can prove a
fallible read safe. The [range test](../../scripts/mlir/test_dialect.py)
widens an unsigned byte to a 64-bit index. At length 256 the branch
disappears. At length 255 the branch remains.

The optimizer converts structured control flow to branches and lowers
the standard dialects to LLVM. Source locations use the same original
file and byte offsets as diagnostics. LLVM debug scopes carry those
locations into object line tables. The linker uses temporary objects.
The driver does not package a dSYM or describe local variables.

## Tradeoffs

The compiler must ship a matching `alunan-opt` with the MLIR tools.
Stock `mlir-opt` cannot verify the Alunan operations. The
[development shell](../../flake.nix) builds the optimizer against
MLIR 23.1.8. The [commands and measurements](../../scripts/mlir/README.md#alunan-mlir)
also cover a local CMake build.

Reading a call in the dump requires following its numeric function
name to the checked graph and its slots to the shared layout. The
launcher and adapters live in a separate LLVM module. Once linked,
the optimizer can internalize calls in both directions. On Thumb,
preserving only startup, the vector table and the EABI memory helpers
as public definitions lets LLVM inline the board callbacks within the
foreground instruction budget.
