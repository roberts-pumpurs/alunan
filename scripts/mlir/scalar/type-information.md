# Which Alunan proofs can MLIR use?

Start with `matches` in [grep.alu](../../../examples/grep.alu). Its two
`Bytes` arguments need four SSA values, a pointer and a length for each.
Return an `i1`. Keep the early return for a longer pattern so the
subtraction is defined. The loop tests `start <= line.len() - pattern.len()`
and `i < pattern.len()` prove that `start + i` fits and both loads are in range.
The [C backend](../../../src/adr_0039_native_backend/mod.rs) emits direct
indexing. [stdio.py](stdio.py) removed its repeated index checks in
`a38f26df`. See the [paired measurements](README.md#runtime-and-build-cost).

## What survives checking?

[compile_observed](../../../src/adr_0036_compiler_architecture/mod.rs)
runs loan and constraint checks before `before_erasure`.
[erase](../../../src/adr_0032_compile_time_enforcement.rs) drops
`CheckRead`, `AssumeLimit`, call bounds, and slice parents. It renumbers
locals. [dump-ir](../../../src/adr_0036_compiler_architecture/dump.rs)
still prints types, operations, control flow, captures, and locations.
The [header check](../checked_ir.py) verifies the declared target and
format version. It cannot establish that the graph passed checking.

`stdio.build` trusts the successful compiler invocation for this build.
It omits redundant guards for the exact `Index`, `Store`, and `Slice`
operations the [checker](../../../src/adr_0061_constraint_checking.rs)
accepted. Fallible operations such as `GetByte` still need their error path.
For supplied text, retain guards or reject unsupported proofs. [lower.py](lower.py)
already tracks index copies and true edges, intersects facts at joins,
and invalidates them on assignment in `verify_indices`.

For richer facts, use [`Signature`, `Body`, and `Op`](../../../src/adr_0059_compiler_data.rs)
directly. Preserve the checker result for the specific use and control-flow
edge through erasure and specialization. Remap operands with the instruction.
A local number or source location alone cannot identify a value across
loop iterations. Consume facts only after the whole program passes.

## What should cross a call?

`stdio.py` allocates `i64` slots and passes addresses for results, arguments,
and handler captures. Follow `lower.py`'s `block_arguments` and `components`
for loop variables and views. Keep [stdio.c](stdio.c)'s pointer ABI and
three-word `Outcome` at the runtime boundary.

| Checked type on arm64 macOS | Proposed internal representation |
| --- | --- |
| `Bool`, `u8`, `u32`, `u64` | `i1`, `i8`, `i32`, `i64`. Zero-extend on widening and truncate for `lowByte`. |
| `Int`, `usize` | Both use `i64`. Choose signed and unsigned comparisons respectively. |
| `Bytes`, `ByteArray` printed as `[u8]` | Pass `!llvm.ptr` and `i64`. Keep the backing array in memory. A slice takes its length from `end - start`. |
| `Arguments` printed as `&[Bytes]` | Keep the argument count and `argv` pointer distinct. Only the original C strings need `strlen`. |
| `Result(shape, errors)` | Carry the tag and typed payload. Bind the success value on the success edge of `Exit::Propagate`. Preserve the error payload on failure. |
| `Buffer`, mutable captures | Keep a shared address where mutation must reach the caller. Reload the pointer and length after a growing append. |

## Which LLVM 21.1.8 promises hold?

* [Alunan checks](../../../src/adr_0041_indexing_and_arithmetic.rs)
  ordinary unsigned arithmetic for fit. Use `arith.addi %i, %one overflow<nuw> : i64`
  for the [bounded increment](fixtures/indexed-scan.alu) and `arith.subi`
  with `nuw` for ordered slice endpoints. [MLIR translates these flags][flags].
  Unsigned fit permits crossing the signed maximum. Adding `nsw` would
  produce [poison][overflow] there.
  Keep `wrappingAdd` flag-free at operand width. For `checkedAdd`, preserve
  the [overflow bit][extended] and error path. Narrow a shift count only
  after proving it is below the [operand width](../../../src/adr_0114_unsigned_bits.rs).
  [`llvm.intr.fshl`][rotate] with identical data operands
  implements rotation modulo that width.
* [`read_input`](../../../src/adr_0039_native_backend/runtime.c)
  checks the count. On success, `n <= requested_length` holds for the
  original destination. On failure, the same word can hold `errno`.
  If the runtime call hides the bound, [`llvm.intr.assume`][assume]
  can express the comparison on the success edge. A false assumption
  [causes undefined behavior][ub]. [`range`][range] needs constant endpoints.
* A logical length alone cannot establish [`inbounds`][gep].
  For a nonzero offset, prove the base and intermediate addresses stay
  within one allocation or one past it, including LLVM's offset arithmetic
  rules. An empty tail allows no load. Use [alignment 1][align] for arbitrary
  byte offsets. Even a [non-null pointer][ptr] one past the end cannot
  promise `dereferenceable(1)`.
* [Loans](../../../src/adr_0060_loan_analysis.rs) can protect
  [subranges](../../../src/adr_0055_disjoint_borrows.rs) of one allocation.
  A move transfers ownership. Two `Bytes` views can overlap.
  For `matches`, [`llvm.readonly`][attrs] and [`llvm.nocapture`][capture]
  fit the direct data pointers. For [argument `noalias`][noalias], consider
  each location accessed through the argument and modified during the call.
  Every access to it must derive from that argument, even in handlers.
  Applying it to a descriptor does not cover its data. For a shorter
  disjoint loan, give the load `alias_scopes = [S]` and the disjoint store
  `noalias_scopes = [S]`. [MLIR exports][scopes] both references to the
  [same scope and domain][domain].
  Omit them if different iterations can alias across the tagged accesses.

## What survives optimization?

[object.py](../object.py) already runs LLVM's [scalar replacement][sroa]
and [loop vectorizer][vector] in `default<O2>`. Compare `mask.ll` with
`mask.opt.ll` and `mask.asm` for surviving guards, descriptor reloads,
and calls in `matches`. MLIR [`mem2reg`][mem] needs removable pointer uses.
MLIR [`sroa`][slots] requires a single destructurable element, so it
cannot split the current two-word `alloca 2 x i64`.

Compare the same loop in generated C. [bench_stdio.py](bench_stdio.py)
compiles C with the runtime in one translation unit. LLVM optimizes the
MLIR object before linking the runtime. Check for surviving runtime calls
before attributing any timing difference to type information.

[flags]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/lib/Conversion/ArithToLLVM/ArithToLLVM.cpp#L82-L157
[overflow]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/include/mlir/Dialect/Arith/IR/ArithOps.td#L216-L241
[extended]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/include/mlir/Dialect/Arith/IR/ArithOps.td#L258-L286
[rotate]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L18033-L18067
[assume]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/test/Target/LLVMIR/llvmir-intrinsics.mlir#L454-L466
[ub]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L29638-L29654
[range]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L1759-L1772
[gep]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L11876-L11926
[align]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L11292-L11300
[ptr]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L1454-L1477
[attrs]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/test/Target/LLVMIR/llvmir.mlir#L2367-L2368
[capture]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/test/Target/LLVMIR/llvmir.mlir#L1206-L1207
[noalias]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L1373-L1424
[scopes]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/lib/Target/LLVMIR/ModuleTranslation.cpp#L1965-L1979
[domain]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/docs/LangRef.rst#L7241-L7262
[sroa]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/lib/Passes/PassBuilderPipelines.cpp#L438-L443
[vector]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/lib/Passes/PassBuilderPipelines.cpp#L1299-L1304
[mem]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/include/mlir/Transforms/Passes.td#L363-L379
[slots]: https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/mlir/lib/Dialect/LLVMIR/IR/LLVMMemorySlot.cpp#L63-L78
