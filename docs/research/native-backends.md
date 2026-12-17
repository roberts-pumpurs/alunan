# How should Alunan turn grep into machine code?

A backend takes a checked function and produces code for a processor.
An object file contains that code and references to other functions.
A linker connects the objects and libraries into an executable.

The [pilot](../../examples/grep.alu) gives us two different tests.
`matches` has a tight byte loop. `report` calls a replaceable writer and
can return an error. Can one backend handle both without hiding an
allocation or changing which bytes we read?

## Where other compilers hand off the work

### Generate C

[Koka](https://koka-lang.github.io/koka/doc/book.html) compiles typed
effects to C. Its [function operations](https://koka-lang.github.io/koka/doc/book.html#sec-opfun)
can invoke a selected handler like an ordinary function when it returns
one answer. Alunan can try the same calling convention for blocking
output. Koka also uses reference counting. Alunan already has its own
rules for ownership and release.

[Clang translates C into LLVM IR](https://clang.llvm.org/docs/Toolchain.html)
before optimization. Choosing C as the compiler's output still gives
us access to LLVM's optimizer. Clang handles the platform rules for
passing C structs, calling functions and returning values. Alunan has
to generate valid C and preserve its own evaluation order.

### Generate an optimizer's input directly

[Mojo's pipeline](https://github.com/modular/modular/blob/78f883bb8e170b19eb0654c6681b0279ae09b6bc/Mojo/docs/compiler/MojoCompilerWalkthrough.md)
uses MLIR to retain language information through several passes. It
eventually translates to LLVM IR for optimization and machine code.
Alunan could emit LLVM IR directly after its own checks. Compare the
[LLVM loop](backends/matcher.ll) with [the C version](backends/matcher.c).
The two `phi` instructions select the incoming values of `start` and
`i` on entry and after a loop iteration. In C, Clang works that out.

[Rust normally uses LLVM](https://rustc-dev-guide.rust-lang.org/backend/codegen.html)
and also supports [Cranelift](https://github.com/rust-lang/rust/blob/main/compiler/rustc_codegen_cranelift/Readme.md).
[Cranelift](https://cranelift.dev/) prioritizes compilation speed.
A Rust compiler can link it as a library and use
[ObjectModule](https://docs.rs/cranelift-object/latest/cranelift_object/struct.ObjectModule.html)
to write native objects ahead of time. This would avoid starting a C
compiler for each build. We would own the translation of function
signatures and data layouts into Cranelift instructions.

[Hare](https://harelang.org/documentation/faq.html) chose
[QBE](https://c9x.me/compile/) so one person could understand the
toolchain. QBE accepts a small text IR and emits assembly. Hare reports
a runtime cost on some workloads. A small compiler and a small grep
executable are separate goals.

### Generate machine code in the language project

[Go](https://go.dev/src/cmd/compile/README) rewrites generic operations
into target instructions and feeds them to its assembler.
[Zig 0.16.0](https://ziglang.org/download/0.16.0/release-notes.html)
describes faster debug builds with its own x86 backend, while the
AArch64 backend was still in development. It also distinguishes
incrementally building LLVM input from LLVM's cost to emit an object.
Reusing a type check does not eliminate that cost. Supporting two
backends would make us test each target's calling convention, result
layout and error paths twice.

## One matcher, four routes

I wrote equivalents of the draft loop in [C11](backends/matcher.c),
[textual LLVM IR](backends/matcher.ll) and [Rust](backends/matcher.rs).
Rust compiled the same source twice. Each function receives two
pointer and length pairs and returns a 32-bit zero or one. The Rust
version uses raw pointers so all four builds rely on the same bounds
argument. The caller must supply valid byte ranges. Alunan would have
to prove the bounds before emitting these loads.

The [driver](backends/driver.c) checked every line of length 0 through
7 against every pattern of length 0 through 4 over bytes 0 and 255.
That gives 255 lines times 31 patterns, or 7,905 pairs per route. All
agreed with a separate `memcmp` search. Empty patterns match at offset
zero. Grep rejects them at its command boundary.

The [report test](backends/report.c) linked separately with each
matcher. All four skipped the writer on a miss, passed the original
slice once on a hit and returned the writer's broken pipe error on
failure. The C matcher and report tests also passed with AddressSanitizer
and UndefinedBehaviorSanitizer.

### Measurements

Medians of 11 runs per route after two warmups. The script rotates the
order. Each column has its own median. Compilation starts with an
existing source or IR file. Linking uses the same prebuilt C driver.
The two throughput columns search for `ark` in a 1 MiB buffer 32 times.
An `x` fails at the first byte. An `a` forces a second comparison.

| Route | Compile ms | Link ms | Total ms | All x MiB/s | All a MiB/s | Matcher code bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| C11 through Clang | 17.24 | 26.19 | 42.97 | 1,868 | 1,246 | 96 |
| LLVM IR through Clang | 14.32 | 25.82 | 39.72 | 1,870 | 1,247 | 100 |
| Rust through LLVM | 32.04 | 26.13 | 58.25 | 1,811 | 1,245 | 104 |
| Rust through Cranelift | 30.36 | 25.90 | 56.47 | 1,870 | 935 | 128 |

The C and LLVM IR routes differed by 3.25 ms in total and less than
one percent in throughput on both inputs. Linking cost more than
compiling either input. Within Rust, Cranelift saved 1.78 ms in total
and scanned the all-`a` input about 25 percent slower. The all-`x`
result went the other way. One input would have been misleading.

All four stripped executables occupied 33,704 bytes and linked only
`libSystem`. The table reports the matcher object's `__text` section.
No matcher object had an undefined symbol. This is a useful check for
unexpected calls, but it cannot establish the [allocation guarantee](../adr/0004-allocation.md)
for a program with handlers.

These are standalone compiler commands on handwritten inputs.
Rust timings include the Rust frontend. They cannot predict the cost
of embedding Cranelift. None of the timings includes Alunan checking,
emitting the input, stripping, streaming I/O or a disk cache hit.

### Reproduce on Apple Silicon

The run used an Apple M4 Pro, macOS 27.2.1, SDK 27.2, Apple Clang
21.0.0, Python 3.14.6 and Rust nightly 2026-11-25 with LLVM 23.1.6.
The [script](backends/compare.py) uses optimization level 2 and
disables Rust panic unwinding. It uses the nightly Cranelift component.
For a separate copy of the matching library, set `CLIF_BACKEND` to
its absolute path.

```sh
rustup toolchain install nightly-2026-11-25 --profile minimal --component rustc-codegen-cranelift
cd docs/research/backends
python3 compare.py
clang -std=c11 -O2 -Rpass-analysis=loop-vectorize -c matcher.c -o /dev/null
```

[LLVM's vectorization remarks](https://llvm.org/docs/Vectorizers.html)
flagged the early exit in the inner loop. Clang could not safely read
ahead. It also selected the host target for the target-independent
LLVM IR input. Rust's Cranelift build warned about a mismatch in
`fp-armv8` support with the prebuilt Rust libraries. This integer-only
object calls neither library. Test floating-point calls and aggregate
returns before drawing conclusions about interoperability.

## WebSocket masking baseline

Can Clang use the four-byte key at both calls to
[`xorCycle`](../../src/library/bytes.alu)? Search from the repository root.

```sh
rg -n 'xorCycle|16384|mask\[0\.\.4\]' examples/websocket/src/frames.alu
rg -n 'fn xorCycle|offset|bitXor' src/library/bytes.alu
```

[The client](../../examples/websocket/src/frames.alu) makes a fresh
mask for each frame and calls the helper on chunks of up to 16,384
bytes. Starting the offset at zero on each call works because a full
chunk contains exactly 4,096 mask cycles. The server reads the mask
and payload before calling the same helper. The helper itself accepts
any nonempty key. A four-byte specialization needs a fact about the
caller.

### Reproduce the optimization remarks

Build the compiler with `cargo build --locked` on Apple silicon.
Start a new shell in the repository root.

```sh
set -e
out=$(mktemp -d)
alu="$PWD/target/debug/alunan"
cd examples/websocket
for bin in client server; do
    "$alu" dump-c --locked --bin "$bin" > "$out/$bin.c"
    xcrun clang -O2 -std=c11 -S -emit-llvm -Rpass=loop-vectorize \
        -Rpass-analysis=loop-vectorize -Rpass-missed=loop-vectorize \
        "$out/$bin.c" -o "$out/$bin.ll" 2> "$out/$bin.remarks"
    rg -n 'xorCycle at line|bytes.alu:5[24]$' "$out/$bin.c"
    rg 'loop not vectorized|vectorized loop' "$out/$bin.remarks"
done
```

Match the generated line numbers in the remarks to the branch and
the key read inside `xorCycle`. At `b6c5dbe`, Apple Clang 21.0.0
(2100.4.1.1) reported a missed loop vectorization in both programs.
It could not establish the bounds for `key[offset]`. The optimized
LLVM IR in each `.ll` file contained scalar byte XORs for this loop.

These remarks identify a candidate for specialization. They give no
timing or evidence about MLIR. Compare a specialized C loop against
the existing optimized C before attributing a speedup to a different
backend.
