# 0039. Emit C11 for the first native grep

Status: Accepted

[Proposed ADR 0254](0254-mlir-backend.md) compares a four-byte mask
specialization in C with direct LLVM and staged MLIR. The
[experiment](../roadmap.md#evaluate-mlir-on-the-websocket-masking-loop)
keeps C as the native reference.

## Context

Can a failed write bypass the release of grep's pending buffer?

```sh
rg -n 'Output\.line|report\(|defer|Buffer\.free' examples/grep.alu
```

Follow the error out of `report` and through the caller's `?` in `search`.
The function's `defer` runs on both success and failure. To check the
translation, find the release on both paths in the compiler output.

## Decision

Keep the compiler in Rust. After the [interpreter](0036-compiler-architecture.md)
passes the pilot tests, translate the same checked graph to C11.
Start on arm64 macOS and invoke Clang to compile and link. Use one
backend for development and optimized builds. Keep generated C
disposable and offer a text dump with source names and locations.

Emit one C file for the pilot. Represent a block with a label when a
branch needs it. Put operations with observable effects in separate
statements so C argument evaluation order cannot reorder them.
Translate an error edge into a branch to its checked destination.
Only the explicit release in the source can consume `pending` here.

Pass borrowed bytes as a pointer and a length. Pass a blocking writer
as a function pointer and context. The [report example](../research/backends/report.c)
returns a tagged result. Its writer can fail without a stack unwind
or a heap allocation. These are internal representations for the
pilot. A public binary interface remains open.

Preserve Alunan's integer rules and borrow guarantees. Emit pointer
accesses only after the checker establishes their bounds. Avoid
assuming that exclusive access permits every C aliasing optimization.
Reject any operation the backend cannot translate safely. Include
the target, compiler versions and flags in [native cache inputs](0038-cache-lifetime.md).

## Entry points

Both engines call [one root main](0072-program-entry-points.md).
The command validates arguments and chooses the exit status.
Search for `visitLines` in the C dump of [line](../../examples/line.alu).
Follow the source locations to [the library loop](../../src/library/visitLines.alu).
Complete lines borrow the read buffer. A deferred release frees the
partial line at EOF or after a failed read, write or allocation.
Run `cargo test --locked pattern_commands` to count requests and
releases with short reads.

## Why start here?

The [matcher experiment](../research/native-backends.md) found similar
throughput for C and handwritten LLVM IR. C lets a Rust developer read
the generated loops and lets Clang handle platform calling conventions.
It adds an external toolchain dependency. A mistake in pointer arithmetic
or integer translation can introduce undefined behavior even when
the source program passed every check.

Keep the interpreter as the reference for program behavior. Revisit
direct LLVM IR if a measured runtime problem needs information we
cannot express in C. Try embedded Cranelift if generating objects
dominates edit time. If linking dominates, measure changes to the
link step first.

## Checks for the native pilot

- Compare interpreter and native output bytes, error values and exit
  status on the [grep cases](../grep.md). Count allocator requests
  separately from memory used by the compiler or interpreter.
- Fail a write on a split line. Observe one final release on both
  paths. Check the source location of the write in the generated dump.
- Compare clean, unchanged and edited builds with the
  [Rust and Go baselines](../README.md#5-compile-and-measure-the-native-pilot).
  Include C emission and linking. Record stripped size, shared
  libraries and cache bytes separately.
