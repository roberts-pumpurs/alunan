# Where should Alunan check a program?

In [grep](../../examples/grep.alu), a failed write exits `report`.
The same error exits a block inside `search`, which still has to free
`pending`. A compiler has to decide where each `?` goes before it can
tell whether the program releases the buffer.

An intermediate representation, or IR, is a data structure the compiler
uses to describe the program. A syntax tree records that the programmer
wrote `?`. A control-flow graph records the next instruction on success
and on failure. Compilers call this translation *lowering*.

## What Mojo keeps until the borrow check

[Mojo's compiler walkthrough](https://github.com/modular/modular/blob/78f883bb8e170b19eb0654c6681b0279ae09b6bc/Mojo/docs/compiler/MojoCompilerWalkthrough.md)
describes three stages of parsing. The compiler registers names,
resolves signatures, then resolves bodies. The parser emits operations
in a source-level language called LIT. It uses lightweight nodes for
deferred expressions. It needs no separate full syntax tree.

The [pass order in Mojo's source](https://github.com/modular/modular/blob/78f883bb8e170b19eb0654c6681b0279ae09b6bc/Mojo/lib/Compiler/Pipeline/Pipeline.cpp#L27-L48)
explains why this works.

1. `LowerSemanticCF` turns source operations such as `return` into
   instructions that end blocks. The compiler can now follow each exit.
2. `CheckLifetimes` checks borrows and inserts destructor calls. At this
   point a reference still records its origin.
3. `LowerLIT` converts those references to pointers in KGEN, where Mojo
   can still work on generic functions before choosing concrete arguments.

Alunan can use the same order. When a release is missing, our
[explicit cleanup rule](../adr/0014-explicit-cleanup.md) requires a
diagnostic at the exit that bypasses it.

Mojo expresses these stages in [MLIR](https://mlir.llvm.org/docs/LangRef/).
A dialect defines operations and types. Several dialects can coexist in
one function. The [MLIR tutorial](https://mlir.llvm.org/docs/Tutorials/Toy/Ch-5/)
turns tensor computations into loops that existing optimizers understand
while leaving a print operation intact. We could do something similar
with a byte loop and an `Output` request. We'd still have to define the
rules for borrows, handlers and release. The case for adopting MLIR gets
stronger when we can name an existing transformation we want to reuse.

## Two Rust functions with one release each

[Rust MIR](https://rustc-dev-guide.rust-lang.org/mir/index.html) represents
a function as blocks of statements. Each block ends with an instruction
that specifies where execution can go next. Rust uses MIR for borrow
checking. Its [constant evaluator](https://rustc-dev-guide.rust-lang.org/const-eval/interpret.html)
also executes MIR.

The [Rust experiment](cleanup_mir.rs) supplies the result of a write.
`function_exit` uses `write?`. `local_exit` uses a `match` to save the
result, as an Alunan `attempt` would. Each calls `pending.free()` once
in the source. The buffer only counts explicit calls. It owns no memory
and has no `Drop` implementation.

```sh
out=$(mktemp -d)
src=docs/research/cleanup_mir.rs
rustc --edition 2024 --test "$src" -o "$out/check"
"$out/check"
rustc --edition 2024 --crate-type lib --emit mir -C panic=abort "$src" -o "$out/cleanup.mir"
cat "$out/cleanup.mir"
```

Both tests passed with rustc 1.96.1 on `aarch64-apple-darwin`. These
block numbers refer to that build. Follow the branch targets in your
own dump if the numbers change.

| Function | Successful write | Failed write |
| --- | --- | --- |
| `function_exit` | Block 3 calls `free` once | Block 4 constructs the error and goes to the return in block 6. Zero calls. |
| `local_exit` | Block 3 goes to block 4, which calls `free` once | Block 2 goes to the same block 4. One call. |

Rust accepts both functions. For a resource with an outstanding
obligation, Alunan must reject the first. Counting calls in the source
would accept both. Running only the success case would miss the bug too.

[Swift's ownership verifier](https://github.com/swiftlang/swift/blob/main/docs/SIL/Ownership.md)
distinguishes uses that end a lifetime from uses that require a live
value. It checks paths through the function, with an exception for paths
that end the program. For Alunan, `pending.bytes()` borrows the owner.
`Buffer.free(move pending, alloc)` consumes it. A transfer to another
owner must move the obligation along with the value.

## Can a handler be an ordinary call?

[Koka's function operations](https://koka-lang.github.io/koka/doc/book.html#sec-opfun)
give a useful limit for the pilot. Its compiler passes handler
information to the operation. When the handler returns once like a
function, the call needs no saved continuation. The
[paper by Xie and Leijen](https://www.microsoft.com/en-us/research/wp-content/uploads/2021/08/genev-icfp21.pdf)
also covers handlers that can save the remaining computation.

Think of a Rust function taking a writer argument. In Alunan, the
programmer sees `needs Output`. The interpreter can pass the selected
writer behind the scenes. A write error is a `Result` value. Switching
to a writer that grows a list also changes the effects the installer
must declare. A [suspending writer](../adr/0005-suspension.md) raises
another question. Who keeps the borrowed line alive while it waits?
Restrict the first interpreter to ordinary calls.

## What changes after an edit?

[Zig's incremental design](https://gist.github.com/mlugg/73b3e60c803006f3556d87c9ed3e8a0e)
tracks dependencies such as a particular name in a namespace and a
function's inferred error set. [Rust's query system](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html)
can stop invalidation when a recomputed answer stays the same.
[Mojo limits early inlining](https://github.com/modular/modular/blob/78f883bb8e170b19eb0654c6681b0279ae09b6bc/Mojo/lib/Compiler/Pipeline/Pipeline.cpp#L78-L85)
in part because copying bodies into callers makes cache entries coarser.

Change `matches` to test a prefix. Keep its signature and contracts.
Under the [definition address proposal](../adr/0002-definition-identity.md),
both `matches` and `report` change address. Three compiler tasks have
different reasons to revisit the edit.

| Task | What the task read | What to do |
| --- | --- | --- |
| Check the call in `report` | Signature and effects of `matches` | Reuse the check if all its inputs still agree. |
| Evaluate `matches(b"bark", b"ark")` at compile time | The matcher implementation and both inputs | Recompute. The answer changes from true to false. |
| Generate native code for a caller that inlined `matches` | The copied body | Regenerate the caller. |

Record those dependencies before designing a disk cache. Count the
functions each edit revisits and time the work, including hashing.
Compare diagnostics and output with a clean build.

## When to choose a native backend

[Go's compiler](https://go.dev/src/cmd/compile/README) does escape
analysis before it converts functions to static single assignment
form, where each assignment defines a fresh value. It then applies
machine-specific rewrites. We can likewise resolve ownership and
allocation while the compiler still knows what a buffer is.

The [first native experiment](native-backends.md) compares
[Cranelift](https://cranelift.dev/) through Rust with three LLVM routes.
Cranelift also accepts IR and generates machine code as a library.
[LLVM](https://llvm.org/docs/tutorial/MyFirstLanguageFrontend/LangImpl03.html)
offers another route. MLIR can feed LLVM, as Mojo does. Choosing how
to represent Alunan's rules leaves that choice open.

These sources give us no comparable timings for Alunan. Use the
[native pilot measurements](../README.md#5-compile-and-measure-the-native-pilot)
before committing to a backend. Check the same bytes, failures and
allocation requests against the interpreter first.
