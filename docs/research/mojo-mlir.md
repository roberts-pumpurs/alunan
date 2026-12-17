# What would Mojo's use of MLIR buy Alunan?

Can a compiler turn [`xorCycle`](../../src/library/bytes.alu) into one
vector XOR per 16 bytes when the [WebSocket client](../../examples/websocket/src/frames.alu)
passes a four-byte mask? The caller knows the length. The loop knows
when to start over. The checker knows which bytes a write can change.
Clang sees what survives the translation to C.

Specialize the call in Rust first. [Clang already emits packed XOR](#what-clang-did-with-the-mask)
for a four-at-a-time C loop. Try MLIR if the actual client still
spends enough time copying and masking to justify another toolchain.
[Proposed ADR 0254](../adr/0254-mlir-backend.md) defines that test.
The interpreter remains the reference for behavior and optimized C
remains the native reference.

## What Mojo actually uses

I read Modular's public source at
[`0ae552ff5038`](https://github.com/modular/modular/tree/0ae552ff503844309c3ea95faebbe8502e310446/Mojo)
and the online LLVM and MLIR manuals on 2026-12-17. This is a source
snapshot. A released compiler can select different passes or defaults.

[Mojo's design](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/docs/site/project/vision.mdx#L275-L303)
distinguishes MLIR Core from the dialects distributed with MLIR.
Core supplies a way to define operations and types, nest regions of
blocks, name values by their definitions and run passes over them.
A [dialect](https://mlir.llvm.org/docs/LangRef/) gives a set of operations
its meaning. The design explicitly excludes `linalg`, `affine` and `scf`
from its account of how Mojo works. KGEN, short for kernel generator,
is Modular's framework on Core. It includes a dialect for representing
parametric programs before anyone picks their compile-time arguments.

The [compiler walkthrough](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/docs/compiler/MojoCompilerWalkthrough.md)
describes the stages. These are the places to check their implementation.

1. The parser registers names, resolves signatures and then checks bodies.
   Its LIT operations retain source concepts such as the origin of a
   reference. [`buildCheckLITPipeline`](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/Pipeline/Pipeline.cpp#L27-L51)
   lowers semantic control flow before it checks lifetimes. The checker
   can follow exits and insert destructors before `LowerLIT` replaces
   references with pointers. Alunan instead checks that the program
   accounts for each [explicit release](../adr/0014-explicit-cleanup.md).
2. A `kgen.generator` describes a function with parameters still to bind.
   POP operations express low-level work such as SIMD arithmetic. The
   [library pipeline](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/Pipeline/Pipeline.cpp#L53-L149)
   can promote memory to values, simplify and inline generators before
   elaboration. That saves repeating some work for every instance.
   The [elaborator](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Elaborator/Elaborator.cpp#L1876-L1918)
   creates concrete functions or struct instances. [Later passes](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/Pipeline/Pipeline.cpp#L152-L212)
   check the result, lower calling conventions and optimize concrete functions.
3. [`buildLowerToLLVMPipeline`](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/ObjectCompiler/KGENToLLVMPipeline.cpp#L26-L63)
   converts KGEN, legalizes and lowers POP, lowers control flow and
   suspension points, then applies target-specific rules. For instance,
   [`lowerPOPSIMDXOr`](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/KGENToLLVM/LowerPOPToLLVM.cpp#L2062-L2064)
   maps a SIMD XOR to `LLVM::XOrOp`. At this point the operation still
   belongs to MLIR's LLVM dialect.
4. The [object compiler](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/ObjectCompiler/ObjectCompiler.cpp#L804-L878)
   calls `mlir::translateModuleToLLVMIR` to construct actual LLVM IR.
   Its [LLVM pass pipeline](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/ObjectCompiler/LLVMPassesPipeline.cpp#L370-L481)
   optimizes the module. The [target machine](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/ObjectCompiler/ObjectCompiler.cpp#L330-L357)
   emits code. A linker still has to resolve external calls.

A Mojo library author can pass a SIMD width as a compile-time argument.
[One implementation of `vectorize`](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/stdlib/std/algorithm/backend/vectorize.mojo#L112-L129)
calls a closure with that width for full groups and width one for the
rest. [Another overload](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/stdlib/std/algorithm/backend/vectorize.mojo#L242-L255)
passes the number of active lanes for the final group. The closure
must respect that count. Neither example shows that a compiler can
discover periodic indexing in an ordinary scalar loop.

## What happened on real programs

In [a June 2026 FAUST discussion](https://forum.modular.com/t/mojo-auto-vectorization-for-generated-dsp-code/3252),
Manuel, posting as `manuelfarzini`, shared assembly for an audio loop. Clang packed the
C++ operations. The Mojo loop used scalar floating-point instructions.
Restructuring the loop added memory traffic. Owen Hilyard recommended
explicit SIMD. The [LLVM pass list in this snapshot](https://github.com/modular/modular/blob/0ae552ff503844309c3ea95faebbe8502e310446/Mojo/lib/Compiler/ObjectCompiler/LLVMPassesPipeline.cpp#L317-L367)
includes SLP, which can pack adjacent scalar operations. That differs
from vectorizing iterations of a loop. Inspect the final loop on each
target before crediting any pass with a speedup.

A [December report against Mojo 1.3.0.dev](https://github.com/modular/modular/issues/7982)
shows a different risk. The reporter traced wrong optimized output to
a stack slot read after its lifetime ended. One variant exited zero
with output missing. Compare actual bytes even on successful exits.
A source loan ending and the storage becoming dead are different events.

These reports describe particular programs. I did not reproduce them.
The source establishes the available passes. It leaves open which
pipeline a particular binary used, what an optimizer inferred about
these buffers and how much time Alunan would spend in each stage.
No published result here measures Alunan masking.

## Which part would change in Alunan?

The [earlier compiler study](compiler-architecture.md#what-mojo-keeps-until-the-borrow-check)
identified the order of control-flow and lifetime checks.
[ADR 0036](../adr/0036-compiler-architecture.md) already gives the
checker and interpreter a common Rust graph. The unresolved question
is whether another representation helps *after* those checks.

Search the actual boundary at Alunan revision `b6c5dbe663af`.

```sh
rg -n 'compile_observed|loan_analysis::check|before_erasure|::erase|fold_comptime' src/adr_0036_compiler_architecture/mod.rs
rg -n 'slice_parents|cleanup_exits|CheckRead|BorrowPlace' src/adr_0032_compile_time_enforcement.rs
rg -n 'Bits::Xor|Op::Store\(|fn emit' src/adr_0039_native_backend/mod.rs
```

[`compile_observed`](../../src/adr_0036_compiler_architecture/mod.rs)
checks each body, then calls `before_erasure`.
[Erasure](../../src/adr_0032_compile_time_enforcement.rs) clears slice
parents and cleanup bookkeeping and removes proof instructions.
Cycle checks and compile-time folding still follow. A backend that
only reads the final `Program` cannot look up that earlier loan state.
A pass can either establish the needed facts again from surviving
operations or retain a specific checked fact and validate that the
call still matches. Emitting every proof as runtime metadata would
undo [compile-time enforcement](../adr/0032-compile-time-enforcement.md).

| Route after checking | Who does the work for this loop? | What Alunan would have to maintain |
| --- | --- | --- |
| Rust graph and C11 | Rust specializes a call and emits a counted loop. [Clang](https://clang.llvm.org/docs/Toolchain.html) builds LLVM IR, chooses instructions and handles the C ABI. | A loop recognizer and valid C. Inspect alias checks, vectorization remarks and assembly. Explicit target intrinsics cost another implementation per instruction set. |
| Rust graph and direct LLVM IR | The same recognizer emits blocks with incoming values, vector loads, a shuffle, XOR and the tail. LLVM optimizes and emits an object. | Target layout, calling conventions, debug locations and every promise about memory and overflow. No separate dialect conversion. |
| Rust graph and staged MLIR | Alunan exposes a regular loop and its legal accesses. MLIR can lower structured loops and vectors before translation to LLVM IR. | The same recognition and legality argument, plus operation selection, conversion, location tracking and a matched MLIR and LLVM toolchain. A second loop must reuse enough work to justify this. |

Replacing the checked graph with a family of Alunan dialects would
also move the interpreter, diagnostics and Lean export. Mojo has
parametric generators to optimize before instantiation. Alunan
[already resolves instances](../../src/adr_0036_compiler_architecture/mod.rs)
before the backend sees them. None of the three routes requires a
new source language construct or a dependency on KGEN.

## What the matcher measured

The [native backend experiment](native-backends.md#measurements) used
[handwritten C](backends/matcher.c) and [handwritten LLVM IR](backends/matcher.ll)
through Clang, plus Rust through LLVM and Cranelift. It never ran MLIR.
The two Clang routes differed by less than one percent in throughput
on each of two repeated-byte inputs. Their median compile times were
17.24 and 14.32 ms. Linking the prebuilt driver took 26.19 and 25.82 ms
respectively. These timings start with backend input already written.

That result supports [ADR 0039](../adr/0039-native-backend.md) for the
first matcher. It says little about a loop that writes every byte,
the cost of generating its input or the value of retaining a known
length across a call. Grep can stop on the first mismatch. A wide load
there needs a separate argument that every lane is readable even when
the source would have skipped it.

## What Clang did with the mask

I built Alunan at `b6c5dbe663af` and inspected its actual client on
arm64 macOS with Apple Clang 21.0.0, build `clang-2100.4.1.1`.
Run these commands from the repository root after building Alunan.

```sh
(cd examples/websocket && ../../target/debug/alunan dump-ir --locked --bin client) |
	rg -B3 'call .*xorCycle'
(cd examples/websocket && ../../target/debug/alunan dump-c --locked --bin client) |
	xcrun clang -std=c11 -O2 -S -Rpass-analysis=loop-vectorize -x c - -o /dev/null
```

Both calls pass a slice with endpoints zero and four. In the generated
C, the helper still compares the offset with the key length on each
iteration. Clang reported that it could not identify a reduction at
the loop test or array bounds at the key read. Replacing
`-o /dev/null` with `-o -` prints assembly. The masking loop compared
the offset with four and used byte loads, scalar `eor` and byte stores.
Clang had already found the constant length.

I also compiled this isolated C11 control with
`xcrun clang -std=c11 -O2 -S -x c - -o -`. It assumes a readable
four-byte key disjoint from the writable range.

```c
#include <stddef.h>
void mask4(unsigned char *d, size_t n, const unsigned char *k) {
	size_t i = 0;
	for (; n - i >= 4; i += 4) {
		d[i] ^= k[0];
		d[i+1] ^= k[1];
		d[i+2] ^= k[2];
		d[i+3] ^= k[3];
	}
	for (; i < n; ++i) d[i] ^= k[i % 4];
}
```

For large enough inputs the assembly included `ld4.16b`, four
`eor.16b` operations and `st4.16b` per 64 bytes. The load separates
every fourth byte into the same register. Each register then needs
one repeated key byte. I also compiled just the remainder loop
starting at zero, with `-Rpass=loop-vectorize`. Clang reported
vectorization but emitted only scalar XOR in the final assembly.

I compared the four-at-a-time function with bytewise XOR using the
[codec fixture's key](../../tests/library/codecs.alu), input byte
`i % 256` at each array position, start offsets 0 through 15 and
lengths 0 through 257 and 16,383 through 16,385. All bytes matched,
including the unchanged prefix and suffix. This standalone test
establishes neither a speedup nor what Clang would emit after inlining
the replacement into the client. It makes a specialized C control
necessary in [the proposed experiment](../adr/0254-mlir-backend.md#experiment).
