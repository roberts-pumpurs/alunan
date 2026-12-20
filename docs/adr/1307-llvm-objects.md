# 1307. Generate LLVM objects from checked programs

## Decision

`alunan build --backend llvm` and `alunan run --backend llvm` pass the
checked program to the [LLVM emitter](../../src/adr_0039_native_backend/llvm/mod.rs).
`dump-llvm` prints its application module before runtime linking.
The default build still uses C.

The original MLIR backend represented some operations as opaque C
expressions. [ADR 1308](1308-alunan-mlir.md) replaces that backend.
[MLIR translation to LLVM IR](https://mlir.llvm.org/docs/TargetLLVMIR/)
requires operations with a translation to LLVM. The checked graph
already describes the control flow, types, host bindings and loans
that those expressions hide. Lowering that graph directly avoids
parsing C or rebuilding the same operations in a second dialect.
It also gives us a second implementation to maintain. The
[paired tests](../../scripts/mlir/README.md#direct-llvm-objects) check
the two implementations against the same programs.

## Where a read waits

Why does a blocked stdin read stop when the peer closes a WebSocket?

```sh
git grep -nE 'Op::Read|fn stdio|fn adapter|alu_net_read_input|stdio_ready' -- \
  src/adr_0039_native_backend/{llvm,runtime.c} src/adr_0071_host_environments/network.c
```

Follow `Op::Read` through `stdio` to `adapter` in `llvm/entry.rs`.
The host plan selects the network adapter for both direct reads and
service calls. Follow `alu_net_read_input` into the shared stream code,
then `stdio_ready` in the network runtime. That wait observes cancellation.
Calling the ordinary read helper directly left a process waiting for stdin
after the peer had gone away.

The same plan lets LLVM remove unused services. For example, search
`git grep -n system_allocator -- src/adr_0039_native_backend/llvm`.
An allocator parameter at entry determines the constant that controls
system allocation and release. An arena-only program can drop both
imports. The native import check still runs on the linked executable.

## Representation and optimization

Application calls pass a result pointer followed by pointers to argument
and service storage. [Layout](../../src/adr_0039_native_backend/llvm/layout.rs)
counts eight-byte words. Byte views contain an address and length.
[Result operations](../../src/adr_0039_native_backend/llvm/results.rs)
locate tags and payloads. Rust bindings, host calls and board operations
convert between these slots and their external calling conventions.

Slots let a callback change a captured value that its caller later reads.
We cannot mark all such pointers `noalias`. Entry-block allocations give
[LLVM's scalar replacement pass](https://llvm.org/docs/Passes.html#sroa-scalar-replacement-of-aggregates)
a chance to split and promote local storage. Escaping slots can still
cost loads and stores. Reading a call in the printed IR also requires
looking up its slot layout in the emitter.

[Scalar lowering](../../src/adr_0039_native_backend/llvm/scalar.rs)
uses the checked integer width and signedness for comparisons. For a
slice, proof that the endpoints are ordered permits `sub nuw` for the
length. An unsigned wrap would produce
[poison](https://llvm.org/docs/LangRef.html#sub-instruction).
The LLVM verifier checks the IR structure. The Alunan checker remains
responsible for the arithmetic proof.

## Linking and limits

On arm64 macOS, [Cargo](../../build.rs) compiles the Rust runtime and
three C adapters to LLVM IR when it builds Alunan. An application build
needs no C translation or C compiler for Alunan code. Rust dependencies
still have their own build tools. Changing a platform adapter requires
rebuilding Alunan.

The [link driver](../../src/adr_0039_native_backend/llvm/link.rs)
uses [llvm-link --only-needed](https://llvm.org/docs/CommandGuide/llvm-link.html)
to resolve runtime references. It preserves `main`, internalizes other
definitions, removes dead globals and runs the O2 pipeline with verification
before and after optimization. [llc](https://llvm.org/docs/CommandGuide/llc.html)
writes the object. The SDK linker adds libSystem and any Rust archive.

The Thumb build supplies board startup code directly and links with
LLD through Zig. Its higher inlining threshold exposes callback targets
in the hardware abstraction layer. The weather verifier checks the
instruction budget, interrupts, DMA and linked memory layout.

The driver rejects other targets. Linux, WASI and Alunan source-level
DWARF remain outside this backend. A successful build of every valid
example tests coverage of those programs. Runtime checks and benchmarks
cover only the inputs and targets in the linked reports.
