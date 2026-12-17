# 0135. Export a checked function to Lean

Status: Accepted for the pure function prototype

## Question

Can a four-byte WebSocket version reach the digit loop?

```sh
rg -n 'validVersion|Version.Supported' examples/websocket/src/handshake.alu
rg -n 'rejectLongVersion|def step|def Program.run' verification examples/websocket/verify
cargo build --locked
(cd examples/websocket && ../../target/debug/alunan dump-lean --locked \
  --bin server --item handshake.alu::validVersion) > target/Subject.lean
```

[The parser](../../examples/websocket/src/handshake.alu) rejects lengths
above three before the first index. Follow the first two branches in
the dump. Both rejection edges reach the same return. The
[theorem](../../examples/websocket/verify/Version.lean) covers every representable
byte string of length four or more. The exported graph returns false
within ten steps. The caller separately checks for version 13.

## Decision

Use the [compiler's](../../src/adr_0058_tooling_defaults.rs) ordinary
check path. Select one root and one concrete function. A file suffix
before `::` disambiguates names. Reject an absent or ambiguous function.
The [exporter](../../src/adr_0102_lean.rs) visits both successors of each
reachable branch and diagnoses unsupported instructions at their source.
It emits nothing on failure.

The compiler prints data for [Alunan.V3](../../verification/Alunan.lean).
Lean checks every operand type, local, branch target, return and literal
before execution. Parameters occupy the first slots in declaration order.
The exporter numbers other slots on first use and blocks in breadth-first
order, starting at zero. The first branch successor is the true edge.

The supported types include Bool, u8, u32, u64, usize and immutable Bytes.
[Fixed local arrays](0191-local-byte-arrays.md) support stores, copies and read-only slices.
The graph can copy or take a local, compare scalars, negate a Boolean,
read lengths and bytes, add, subtract, [multiply](0166-unsigned-products.md),
wrap an addition, compute
[unsigned quotients and remainders](0156-unsigned-division.md) and loop.
The selected target supplies the width of usize. A step reads operands
before writing its destination. Take clears its source. An invalid read,
unchecked index, zero divisor or out-of-range ordinary sum or difference
gets stuck.

`Program.run` rejects malformed graphs and arguments with `none`.
It returns the final value, a stuck state or the running frame when the
step budget expires. `explore_steps` relates bounded execution to the
finite step relation. A running frame alone tells us nothing about
divergence.

The graph and source map have separate BLAKE3 fingerprints for comparing
dumps. The map lists the declaration first, then each instruction and
exit in printed order. File names use numeric bytes. Offsets count
original source bytes starting at zero and exclude the end. To find a
site, search for [its function, block and offset](0139-report-refinement.md)
or use `dump-ir` for line numbers.
The map covers surviving operations. It cannot explain erased checks.

## Evidence and limits

With Lean 4.36.0 available through elan, run the
[comparison](../../tests/lean.py) after building the debug compiler.

```sh
ELAN_TOOLCHAIN=leanprover/lean4:v4.36.0 python3 tests/lean.py
```

The test compares the interpreter, native executable and Lean. It
compiles the matcher and version parser in small drivers and checks
their graph fingerprints against the original roots. A separate
wasm32 case checks word wrap in Lean. Corrupting a branch target must
fail the graph check. Changing the final digit test from `<=` to `<`
must break the claim for 255.

These proofs concern the exported graph. They rely on the compiler
to translate the source correctly. [The second version](0136-lean-requests.md)
adds calls, capture-free handlers and Result propagation. Refinements
remain unsupported. Each dump uses the name `Subject` in an isolated Lean
project. The fingerprints grant no cache reuse or proof identity.
[Required Lean proofs](0140-required-lean-proofs.md) bind a reviewed
claim to its inputs. Packages without claims need no Lean installation.
