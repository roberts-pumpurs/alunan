# 0254. Test staged MLIR lowering on checked byte loops

Status: Proposed

Scope: [Compiler and tooling](README.md#compiler-and-tooling)

## Question

Which mask byte changes payload byte 16,384, counting from zero?
Can a compiler load 16 bytes at once for the last iteration?

```sh
rg -n 'fn sendClient|fn readPayload|Entropy.fill|16384|xorCycle|sendAllBefore' examples/websocket/src/frames.alu
rg -n 'fn xorCycle|offset|bitXor' src/library/bytes.alu
```

Follow `at` and `count` through [`sendClient`](../../examples/websocket/src/frames.alu).
The client gets one fresh mask per frame. It sends the prefix and mask,
then copies, masks and sends each chunk. [`xorCycle`](../../src/library/bytes.alu)
starts at offset zero on every call. Each nonfinal chunk has 16,384
bytes, a multiple of four. Byte 16,384 therefore uses `mask[0]`.
For a 16,385-byte payload the second call has only one byte. Even
though the scratch array is larger, the loan ends after that byte.

On receive, follow the role test in `readPayload`. Only the server
reads a mask. It reads the whole payload before it calls `xorCycle`.
Both callers pass `&mask[0..4]`. The helper's contract alone proves
only that the key is nonempty. Looking up the helper misses the
specialization. Looking up the calls alone misses the offset reset.

## Proposal

Keep [one checked Rust graph](0036-compiler-architecture.md), the
interpreter and the [C11 backend](0039-native-backend.md). Test one
alternative way to generate an object for selected loops. Leave the
caller, host providers and link checks in place. This proposal changes
no command, project setting, dependency or default backend.

[Mojo keeps parametric operations until it can specialize them](../research/mojo-mlir.md#what-mojo-actually-uses).
Apply that idea to the known key length. A [standalone C loop](../research/mojo-mlir.md#what-clang-did-with-the-mask)
already produced packed XOR. Test that shape in the actual caller first.
Would reusing MLIR's loop and vector conversions on two operations
justify a second toolchain? The [matcher timings](../research/mojo-mlir.md#what-the-matcher-measured)
cannot answer it.

### Preserve the reason for the rewrite

Run the ordinary checks for `check`, `build` and `run` before selecting
any optimized body. Keep [loan analysis](0060-loan-analysis.md),
moves, allocator identity, termination, effect and grant checks in Rust.
Do not optimize away a forbidden call before checking its requirements.

Start with direct calls whose arguments trace to a fresh local mask
and a distinct live destination. Require a checked four-byte view,
unit byte stride and exclusive access to the destination throughout
the call. In `readPayload`, establish that the incoming loan cannot
refer to the fresh mask created inside that function. If the surviving
graph cannot establish these facts, leave the call alone. Only if
needed, retain a compile-time record at
[`before_erasure`](../../src/adr_0036_compiler_architecture/mod.rs).
Bind it to the caller, call instruction, operand ranges and checked
callee body. Revalidate it after folding. [Erasure](../../src/adr_0032_compile_time_enforcement.rs)
discards loan bookkeeping. A source location alone cannot identify
the operation after a rewrite.

Match the checked operations and control flow, never a function name.
Require zero initial counters, a reset at key length before the read,
one XOR store to the current byte and unit increments on every back
edge. Require no other live result. Decline an early exit, a read of
the previous output, an extra request or a store that could change the
key. For example, with overlapping storage a write to byte zero could
change the key read four iterations later. Loading the key once would
change the result. Reject invalid source loans as usual. Keep valid
loops with unknown independence or other key lengths on their original
path. Add no speculative runtime check.

### Lower one call

At the store, `offset = i % 4`. Initially both counters are zero.
After a store the offset is one through four. The next reset maps
four to zero and preserves the other three values. This proves the
index by induction. Only the length is constant. Read the actual mask
on each invocation.

This is pseudocode for one candidate with 16 byte lanes.

```text
end = n - (n % 16)
i = 0
if end != 0
	k = load4(key, 0)
	m = shuffle(k, [0,1,2,3, 0,1,2,3, 0,1,2,3, 0,1,2,3])
	while i < end
		x = load16(dest, i)
		store16(dest, i, xor(x, m))
		i = i + 16
while i < n
	dest[i] = xor(dest[i], key[i % 4])
	i = i + 1
```

At a vector iteration, `i` and `end` are multiples of 16. Thus
`i + 16 <= end <= n` and lane `j` uses key byte `j % 4`.
The tail runs zero through 15 times. Its guard proves `i + 1 <= n`.
Rounding down avoids an overflowing `n + 15`. Preserve unsigned
[target-width arithmetic](0041-indexing-and-arithmetic.md) at every
step. Keep explicit wrapping operations distinct. Load bytes in memory
order with alignment one. Never read a full vector from the four-byte
key or past either slice. For 19 bytes the tail uses key bytes 0, 1
and 2. A different chunk size in the caller requires a separate check
of the frame offset. The rewrite must preserve each call's reset.

### What each representation must do

Give all candidates the same checked loop and target. Start with a
private C calling convention for the outlined loop, with a byte
pointer, a `size_t` length and a pointer to four readable bytes.
Consume no owner and retain no pointer. Compare the same call boundary
in all routes and keep the ordinary C build free to inline as a control.

1. Emit a scalar C loop using `key[i % 4]`. Try four separate key
   bytes and an unrolled body. Inspect Clang's loop remarks and final
   code. Compare an explicit SIMD implementation too, using safe
   unaligned transfers. All these options work without MLIR.
2. As a control, emit LLVM IR directly for the same vector plan.
   Use an unsigned loop comparison, byte-addressed offsets, a shuffle,
   vector XOR and scalar remainder. Check the target layout and ABI.
   Avoid C `restrict`. Justify any [LLVM promises](https://llvm.org/docs/LangRef.html)
   such as `noalias`, lifetime markers, stronger alignment, `inbounds`
   or no-wrap flags. Audit flags introduced by conversion as well.
3. For MLIR, use `func` for the kernel, `arith` for unsigned comparisons,
   remainder and XOR, and [`scf.for`](https://mlir.llvm.org/docs/Dialects/SCFDialect/)
   with `unsignedCmp` for each counted range. Match the `index` width
   to the target. Prove that byte offsets also fit the signed pointer
   offsets used by the conversion. Decline the rewrite if they may
   exceed that range. Use `memref` for contiguous borrowed bytes.
   Construct descriptors inside an adapter. Their [default layout](https://mlir.llvm.org/docs/TargetLLVMIR/)
   includes sizes, offsets and strides that the C caller does not pass.
   Express the full groups with [`vector.load`, `vector.shuffle` and
   `vector.store`](https://mlir.llvm.org/docs/Dialects/Vector/) around
   `arith.xori` on `vector<16xi8>`. Use scalar loads and stores for the tail.

Reuse [`convert-scf-to-cf` and `convert-vector-to-llvm`](https://mlir.llvm.org/docs/Passes/)
and compatible arithmetic, function, control-flow and memory conversions.
Check the IR after each stage. Require [full conversion](https://mlir.llvm.org/docs/DialectConversion/)
to translatable operations with no unresolved casts. Translate the LLVM
dialect to LLVM IR, verify it, optimize and emit an object. A failed
conversion fails the experiment. Report which calls actually took the
new path so the C control cannot pass for an MLIR result.

Alunan still has to discover the loop and prove that widening is legal.
The proposed passes consume an explicit vector plan. They do not infer
it. Defer a custom dialect until two transformations need a fact that
standard operations cannot retain. In particular, leave effectful
control flow in the caller. A future operation for a request would
need rules for ordering, failure and suspension even when it touches
no visible memory.

### Preserve behavior and evidence

Keep the original success and error edges, handlers, capabilities,
suspension points and scheduled releases. Moving a mask load above
`Entropy.fill` would read the wrong value. An error after a partial
write must preserve the confirmed count and prevent a later send.
Keep the buffer alive until the send completes. In the [grep control](../../examples/grep.alu),
fail a write on a split line and observe one release to the right
allocator. Check grants, imports and allocation counts as well as output.

Keep the checked dump and Lean input independent of code generation.
In a separate experiment dump, record the call span and the helper's
read, store and branch spans. Carry those locations through MLIR and
LLVM debug information. Trace a failed conversion and an emitted tail
access back to both files. A search of the source cannot tell whether
a call specialized. The dump must show its evidence or why it stayed
scalar. This extra trace is a cost of the proposal.

[Lean can model mutable subranges](0197-mutable-ranges.md).
Two gaps remain before we can use that model here.
[`check_contract`](../../src/adr_0102_lean/calls.rs) rejects the
refined key parameter before [the exporter](../../src/adr_0102_lean.rs)
reaches `Op::Bits`, which it also rejects. Model the nonempty key
requirement and byte XOR first. Export a driver with a local array
and an internal mutable loan. Relate the actual exported
loop to the pointwise XOR specification for all valid lengths and keys
of length four. Prove that the vector plan and tail produce the same
bytes, preserve neighboring bytes and terminate at both word widths.
Export the chosen width, lane indices, bounds and tail start from
the plan that actually drives code generation. Have Lean compare
that plan with the checked loop. A theorem about a separately written
list function alone leaves the translation unchecked.

Mutate the reset, a shuffle lane and the tail bound independently.
Each well-typed change must break the proof or the correspondence
check. A changed source span must update the map without changing the
loop semantics. Neither Lean nor an IR verifier establishes that the
frontend, export, C adapter, MLIR passes, LLVM, linker and runtime
implement those models correctly. Test the final binaries too.

## Experiment

Each phase can end the investigation. Archive the inputs, tool versions,
commands, dumps and raw samples with the result.

1. **Establish the baseline.** Run the commands below. Expand the
   [codec case](../../tests/library/codecs.alu) into a command with
   no native services or Rust bridge. Copy a runtime key into a fresh
   four-byte array and pass the same slices as `sendClient`. Compare
   every byte, including neighbors, with an independent bytewise
   oracle. Compare status and diagnostics between engines. Profile
   real client sends and server receives. Test the specialized C forms
   in the same programs. Stop if eliminating all copy and mask work would still
   save less than 10% of CPU time per frame.
2. **Check the transformation.** Prove the loop and range claims above.
   Run the same corpus through direct LLVM and a scalar MLIR lowering,
   then enable the vector plan. Require the proof mutations to fail.
   Inspect the optimized IR and assembly for full vectors and a bounded
   tail. Test lengths 0 through 65 and one below, at and above 16,384.
   Vary initial alignment, random masks, high bits and neighboring bytes.
   Use guard pages to catch overreads. Try key lengths 1, 3 and 5,
   unknown lengths and a loop with an early exit. Require no rewrite.
   Reject a zero-length key and conflicting loans before code generation.
3. **Run the programs.** Exercise both WebSocket roles against
   [independent peers](../../examples/websocket/verify.py). Decode each
   frame with its transmitted key. Include fragmented messages, empty
   frames, a 1 MiB binary message, a partial send followed by failure
   and short reads. Reuse the loop and vector conversions on
   [`copyBytes`](../../src/library/bytes.alu) with unequal slice lengths
   and an untouched suffix. Measure the combined copy and mask path.
   Keep grep as an early-exit and cleanup control.
4. **Measure toolchain costs.** Start on arm64 macOS with pinned
   `mlir-opt`, `mlir-translate` and matching LLVM tools outside the
   normal build. Count process startup, text parsing and serialization.
   An embedded alternative adds native libraries, bindings and version
   coupling. Repeat on arm64 and x86-64 Linux. Record installation bytes,
   CI build time, peak memory and the changes needed for one tool upgrade.
   Keep [WASI and Thumb](../../src/adr_0069_compilation_targets.rs) on C.
   Check their 32-bit bounds, component imports and board link constraints
   independently. A native object establishes none of them.

```sh
target/debug/alunan run tests/library/codecs.alu
target/debug/alunan build tests/library/codecs.alu -o target/debug/codec-0254
target/debug/codec-0254
target/debug/alunan dump-lean --machine --item zzAluLib_core_bytes_xorCycle tests/library/codecs.alu
```

At the proposal revision both executions succeeded. The fixture checks
that masking `Hello` with `37 fa 21 3d` gives `7f 9f 4d 51 58`. The last
command failed at the declaration as expected. Find the internal name
again with `dump-ir` if it changes. The [command dispatcher](../../src/adr_0058_tooling_defaults.rs)
uses [the interpreter](../../src/adr_0000_first_compiler.rs) for this
fixture. For a native TCP program, `run` launches a binary. Comparing
that with `build` would test the same backend twice.

### Measurements and decision

Compare today's [optimized C build](../../src/adr_0040_compiler_distribution.rs),
the best specialized C, direct LLVM and both MLIR variants. Match
hardware, CPU features, ABI, optimization level, runtime, linker and
input order across variants. Also run C through Clang from the same
LLVM release to isolate toolchain differences. Rotate variants after
warmup. Report paired medians and dispersion across repeated fresh
processes. Verify output outside the timed interval. Report kernel
throughput, CPU time per frame and wall time for a fixed volume on
loopback separately. Fix the mix of frame sizes before comparing.

Time checking, specialization, emission, MLIR passes, LLVM optimization
and object generation separately where available. Compile to an object
and time linking separately with the same driver. Also time unmodified
end-to-end commands. Record stripped size and cache bytes. Repeat clean,
unchanged and after edits to the loop, caller slice length and an
unrelated function. Compare each warm result with a clean build.

Keep [proof reuse](0038-cache-lifetime.md) separate from object reuse.
Start without a new disk cache. Any future object key must cover the
checked body and specialized callees, call facts, target layout and
features, tool versions, pass pipeline, flags and runtime ABI. Refresh
source locations on line shifts. Change the tool version, target and
mask length separately and check that stale code cannot survive.

Propose a follow-up decision only if all semantic checks pass and
the same conversions serve both loops. Require a repeatable reduction
of at least 10% in median CPU time per frame over the fastest correct
C variant on both CPU families, with no more than 10% extra median
edit-to-executable time. Require the gain to exceed run-to-run noise.
These proposed budgets require a gain visible in the whole program
and limit the build delay paid on every edit. They are judgment calls.
No timing in the matcher experiment predicts either result.

Drop the MLIR path if it misses either budget, if direct LLVM matches
its performance with less code to maintain, or if a target needs weaker
checks. Keep C if the results are inconclusive. A successful experiment
would justify reviewing a limited backend in a new decision. It would
leave [ADR 0036](0036-compiler-architecture.md) and
[ADR 0039](0039-native-backend.md) in force.
