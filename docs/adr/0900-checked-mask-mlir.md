# 0900. Lower the checked four-byte mask through MLIR

Accepted for the [Wave 7 experiment](../post-wave-6.md#wave-7-make-edits-fast-and-start-the-mlir-comparison)
on arm64 macOS.

## Question

For a 16,385-byte frame, can the last XOR read another 15 bytes from
the client's scratch array? Which byte of the key does it use?

```sh
rg -n 'fn sendClient|Entropy.fill|16384|xorCycle|fn readPayload' examples/websocket/src/frames.alu
rg -n 'fn xorCycle|offset|bitXor' src/library/bytes.alu
rg -n 'xorCycle|Hello' tests/library/codecs.alu
```

Follow `at` and `count` in [sendClient](../../examples/websocket/src/frames.alu).
The first call covers 4,096 complete key cycles. The second lends
one byte of the array and starts at key byte zero. The last call
can only read and write that one destination byte. On receive,
`readPayload` reads the mask and payload before the server calls
[xorCycle](../../src/library/bytes.alu).
The helper resets its offset on every call. A split after five bytes
would need a caller that accounts for the consumed key byte.

## Decision

Build one linkable object with an [optional tool](../../scripts/mlir/build.py).
Leave the WebSocket binaries, the interpreter and the C backend unchanged.
[ADR 0254](0254-mlir-backend.md) supplies the vector plan.
[Wave 11](../post-wave-6.md#wave-11-switch-supported-targets-to-mlir)
covers general lowering and target selection.

```c
void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key);
```

The caller lends exclusive access to `length` initialized bytes and
read access to four separate key bytes. Both ranges must stay live and
disjoint until return. Byte alignment suffices. The object takes no
owner and retains no pointer. Each call starts at phase zero and uses
the current key. Require `length <= PTRDIFF_MAX` so every byte offset
fits a signed 64-bit pointer displacement. The codec and frame chunks
fit this limit.

The helper signature only proves that the key is nonempty. The private
ABI supplies the stronger length and separation premises. The
[graph dump](../../src/adr_0036_compiler_architecture/dump.rs) follows
checking and loan erasure. It cannot certify those premises for a new
caller. No program call is redirected. Other key lengths still use
the original helper. Host requests, sends, suspension and cleanup stay
in the callers. This experiment adds no grants.

## How to check the translation

Run these commands at the repository root with Nix, Python 3.9 or later,
Xcode and the Alunan compiler for this revision. Export `ALUNAN` with
the compiler's absolute path.

```sh
sh scripts/mlir/toolchain.sh
(
    set -e
    export HOME="$PWD/target/mask-home" TMPDIR="$PWD/target/mask-tmp"
    mkdir -p "$HOME" "$TMPDIR"
    python3 -B scripts/mlir/build.py target/mask
    python3 -B scripts/mlir/test_lower.py < target/mask/checked.dump
    python3 -B scripts/mlir/check.py target/mask
    target/mlir-21.1.8/bin/llvm-dwarfdump --verify target/mask/mask.o
)
```

The [toolchain script](../../scripts/mlir/toolchain.sh) copies the signed
Nix cache closure for LLVM and MLIR 21.1.8 into `target/mlir-21.1.8`.
Each wrapper sets the library path for its own process. The private
store took 930 MiB here. The script changes no profile or shared store.

The build runs `alunan dump-ir tests/library/codecs.alu`. The reader
requires [one checked arm64 macOS graph](1300-checked-scalar-mlir.md). Inspect
`target/mask/checked.dump` for the call and the six blocks of the helper.
The codec, locked WebSocket client and locked server dumps at
`190c12071b3458d2682846592020a9ac6922f2f4` gave identical helper text
apart from the function number. To check the callers, run
`"$ALUNAN" dump-ir --locked --bin client` and repeat for `server`
in `examples/websocket`. Search for `xorCycle` in both dumps.

## Bounds and source locations

The offset starts at zero. After each store it advances by one.
Before the next read, the reset maps four to zero and leaves one
through three unchanged. Thus byte `i` uses `key[i % 4]`.
Let `end = length - length % 16`. For each multiple of 16 below
`end`, adding 16 stays within `end`. Lane `j` uses key byte `j % 4`.
The tail reads `end + j` while `j < length % 16`. Its first byte
uses key byte zero because `end` is a multiple of four.
These bounds preserve [ordinary unsigned arithmetic](0041-indexing-and-arithmetic.md)
and allow zero through 15 scalar stores.

The [lowerer](../../scripts/mlir/lower.py) requires a call with adjacent
definitions of a byte slice and a four-byte literal. It compares all
blocks, operands, types and edges with `LOOP`. A changed reset, extra
store or different call stops emission. The comparison also rejects
harmless local renumbering. This makes the first translation easy to
audit at the cost of depending on the compiler's dump format.
The helper and call locations come from the dump. A search of the
source alone cannot show whether the matcher accepted the graph.

The `llvm.bareptr` convention needs static memrefs. A zero-length
memref carries the destination address until `memref.reinterpret_cast`
sets the length and unit stride. The key view has size four.
Both `scf.while` loops use `arith.cmpi ult` so their unsigned tests
survive conversion. Check for `icmp ult` before LLVM optimization.
The scalar memref conversion adds `inbounds nuw` to pointer offsets.
The live ranges and the displacement limit justify those flags.
The vector counter never exceeds `end`. The tail counter never
exceeds 15, so even signed addition of one to that counter fits.

The [object pipeline](../../scripts/mlir/object.py) saves each stage
and prints its command, status and elapsed nanoseconds as JSON.
Inspect `mask.cf.mlir` after control flow conversion and `mask.llvm.mlir`
after conversion to the LLVM dialect. Compare `mask.ll` with `mask.opt.ll`
after `opt -mtriple=arm64-apple-macosx11.0.0 -passes=verify,default<O2>,verify`.
The optimizer inferred `captures(none)` for both pointers and `readonly`
for the key. All loads and stores kept alignment one.

```sh
rg -n 'eor|ldr|str|bytes.alu' target/mask/mask.asm
target/mlir-21.1.8/bin/llvm-dwarfdump --debug-info target/mask/mask.o
```

In the `llc -O2 -filetype=obj` output, `ldr s0` reads four key bytes.
Each full block uses `ldr q1`, `eor.16b` and `str q1`. The tail uses
two `ldrb` instructions, `eor` and `strb`. The store at offset `0x54`
maps to `src/library/bytes.alu` line 54. The DWARF call site names
`tests/library/codecs.alu` line 53, column 5 in this measurement.
The [Base64 migration](1101-base64-package.md) moved the call to line 41. Absolute paths prevent
the debugger from looking for the helper under the caller's directory.
They also make the object depend on the checkout path.

## Results on arm64 macOS

The [driver](../../scripts/mlir/check.py) passed 74 frames and 67,798
payload bytes against [interpreted Alunan](../../scripts/mlir/check.alu)
and the same program compiled through C at `-O2`. It ran the existing
codec program too. The [C check](../../scripts/mlir/check.c) compares
all mapped bytes with an independent loop, including the key and both
margins. Three layouts put each range next to guard pages or start it
at an unaligned address. Inputs include lengths 0 through 65, 16,383,
16,384 and 16,385, plus the same data with a different key.

Changing the first shuffle lane from 0 to 1 passed MLIR verification.
The linked check failed at byte zero of the first 16-byte input.
Resetting the key after five bytes without rotating it made the C
reference exit with status 7. The [graph tests](../../scripts/mlir/test_lower.py)
also rejected an extra store, a changed reset and a missing back edge.
The compiler rejected overlapping slices and an empty key before
emitting a dump.

Five sequential runs used separate output directories and a warm
proof cache on an Apple M5 Max with macOS 27.0.1 and Apple Clang 21.0.0.
All five objects matched byte for byte. Each cell gives wall time in
milliseconds, including process startup and file I/O. The supplied
debug compiler checks and prints the graph in one command.

| Stage | Run 1 | Run 2 | Run 3 | Run 4 | Run 5 | Median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Check and dump | 208.93 | 33.82 | 36.55 | 33.92 | 43.50 | 36.55 |
| Match and emit MLIR | 81.47 | 60.13 | 60.72 | 45.22 | 56.68 | 60.13 |
| Convert control flow | 494.03 | 74.32 | 73.77 | 47.08 | 50.44 | 73.77 |
| Convert to LLVM dialect | 96.51 | 76.19 | 84.22 | 49.99 | 52.25 | 76.19 |
| Translate to LLVM IR | 73.27 | 60.56 | 54.39 | 46.73 | 53.06 | 54.39 |
| Optimize LLVM IR | 281.90 | 51.81 | 43.79 | 31.12 | 39.35 | 43.79 |
| Emit object | 132.31 | 38.12 | 42.10 | 32.39 | 57.60 | 42.10 |
| Compile C driver | 126.14 | 80.06 | 130.87 | 57.53 | 90.42 | 90.42 |
| Link driver with object | 57.24 | 67.57 | 60.40 | 47.80 | 52.04 | 57.24 |

These samples measure the separate tools on one checkout. They do
not establish an application speedup, an edit latency budget or a
proof of correspondence for arbitrary callers. Other targets and
automatic specialization of WebSocket calls remain open.

## Paired masking results

Run the [same driver](../../scripts/masking/bench.py) after building the
object above. Use a fresh output directory.

```sh
python3 -B scripts/masking/bench.py "$ALUNAN" --output target/paired --mlir target/mask/mask.o
```

The [96 samples](../../scripts/masking/paired-arm64-macos.json) use
Alunan and the driver at `46c5da11` with the lowering from `fb617365`.
Paths in the report use `$ALUNAN` and the directories above. The
interpreter and native executable each passed 493 calls. Each linked
object passed 490 calls before timing. The driver rotated the first
candidate over eight rounds per length on an M5 Max running macOS
27.0.1. The one-minute load average was 36.87 on 18 logical CPUs.

| Payload bytes | Generated C | Scalar C | Four-byte C | MLIR |
| ---: | ---: | ---: | ---: | ---: |
| 16,383 | 1.03 | 3.43 | 53.48 | 48.80 |
| 16,384 | 0.99 | 3.18 | 54.96 | 43.46 |
| 16,385 | 1.16 | 3.53 | 54.44 | 46.77 |

Cells give median payload GB/s by elapsed time on one hot buffer. At
16,384 bytes the ranges overlapped. Specialized C ran at 45.24 to 56.07
GB/s and MLIR at 36.97 to 56.58. From the checked dump to the object,
the six MLIR and LLVM steps took 392.59 ms in this run. Linking the
benchmark with the object took another 42.63 ms. The raw report separates
those steps from the debug compiler's initial check and dump.

Keep specialized C as a control. The generic loop alone would overstate
the benefit of changing backends. Profile the peers before spending more
time on this kernel.
