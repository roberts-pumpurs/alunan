# 0801. Compare WebSocket masking on the same byte ranges

## Question

Does Clang use a packed XOR for the last 17 bytes of a client frame?
Which key byte does it use for the last byte?

```sh
rg -n 'fn sendClient|fn readPayload|16384|xorCycle' examples/websocket/src/frames.alu
rg -n 'fn xorCycle|offset|bitXor' src/library/bytes.alu
rg -n 'xorCycle|alunan_xor4' scripts/masking
```

Follow `at` and `count` in [sendClient](../../examples/websocket/src/frames.alu).
For a 16,401-byte frame, the client masks 16,384 bytes and then 17.
Both calls start at key byte zero. The first call spans 4,096 cycles,
so the last byte of the second call also uses key byte zero. Only 17
bytes of the scratch array belong to that call. On the server,
`readPayload` masks the entire frame in one call.

[The helper](../../src/library/bytes.alu) accepts any nonempty key.
Only the callers establish a four-byte length. To see which instructions
Clang emitted, follow the generated source lines into the object.
Clang can inline one helper at several sites.

## Decision

Use the [checked caller](../../scripts/masking/mask.alu) and a separate
object for each implementation in the [comparison](../../scripts/masking/bench.py).
Keep the [ordinary C build](0039-native-backend.md) unchanged.
Use this private entry point for the [first lowering](0254-mlir-backend.md).

```c
void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key);
```

The caller supplies disjoint byte ranges with alignment one. The key has
exactly four readable bytes. Update only the `length` bytes of
`dest` in place. For each index `i < length`, XOR the original byte with
`key[i % 4]`. Leave the key unchanged. Retain neither pointer. An empty
destination permits no destination access. A partial vector gives no
permission to load the rest of the backing array.

Every call starts at zero. To continue a frame after five bytes, pass
the key in order 1, 2, 3, 0. Start a new frame with its own unrotated
key. Other key lengths stay on the generic Alunan path.

A separate object gives each candidate the same call boundary. It also
prevents inlining into the timed caller. Check the two actual programs
separately before drawing conclusions about the compiler.

## Inspect the WebSocket objects

With `ALUNAN` set to an absolute compiler path, run this on macOS from
the repository root. Match the XOR in the C dump to its instruction
addresses with the debug line table.

```sh
(
    set -eu
    mkdir -p target
    out=$(mktemp -d "$PWD/target/mask-peers.XXXXXX")
    cd examples/websocket
    for bin in client server; do
        c="$out/$bin.c"
        obj="$out/$bin.o"
        "$ALUNAN" dump-c --locked --bin "$bin" > "$c"
        xcrun clang -O2 -std=c11 -gline-tables-only -c "$c" -o "$obj" \
            -Rpass=loop-vectorize -Rpass-analysis=loop-vectorize \
            -Rpass-missed=loop-vectorize 2> "$out/$bin.remarks"
        rg -n 'xorCycle at line|bytes.alu:5[24]$' "$c"
        line=$(awk '/\^ .*bytes.alu:54$/ { print NR; exit }' "$c")
        xcrun dwarfdump --debug-line "$obj" |
            awk -v n="$line" '$2 == n {print substr($1,3)}' > "$out/$bin.addr"
        xcrun otool -tvV "$obj" | grep -F -f "$out/$bin.addr" -C1
    done
    echo "$out"
)
```

On `7fe8e68b`, Apple Clang 21.0.0 reported unknown array bounds at
`key[offset]` on client C line 5381 and server C line 4639. The next
line mapped to four scalar `eor` instructions in the client and two
groups of four in the server. Each group handled three individual bytes
per iteration and one byte per tail iteration. Look for `ldrb` and
`strb` around the XORs. Unrolling alone did not produce packed XOR.

## Run the comparison

Use the same compiler for both commands. Run from the repository root
with Python 3.9 or later, Clang and `objdump`. Give each run an empty directory.

```sh
"$ALUNAN" dump-ir scripts/masking/mask.alu | rg 'xorCycle|bytes.alu:5[234]'
python3 -B scripts/masking/bench.py "$ALUNAN" --output target/mask-c
```

For a paired run, build one native object for the same target from
the same checked loop. Append `--mlir path/to/kernel.o` and change
the output directory. The driver links that object separately and
runs the same checks before timing. The object producer must record
the lowering commands, tool versions and object build costs. The
driver can measure only its link and execution and cannot establish
the object's origin.

The driver finds `zzAluLib_core_bytes_xorCycle` in the C dump and
calls the generated function with the key length fixed at four.
If the emitter changes its spelling or slice layout, inspect
`dump.c` and update `adapter` in the driver. This dependency on an
internal C format keeps a copy of the loop out of the benchmark.

The [scalar control](../../scripts/masking/scalar.c) uses `key[i % 4]`
with both loop and SLP vectorization disabled. The
[specialization](../../scripts/masking/specialized.c) reads the four
key bytes once for whole groups. Clang reported a width of 16 for
that loop. Each iteration handles four bytes. In `specialized.asm`,
look for four `eor.16b` instructions between paired loads and stores
in the 64-byte loop. Smaller blocks cover 32 and four bytes. A test
of `length & 3` bounds the final byte loads, XORs and stores.

## Check the bytes before timing

Run the [verifier](../../scripts/masking/verify.py) alone to check an
object without timing it.

```sh
python3 -B scripts/masking/verify.py "$ALUNAN" target/mask-c/checked.o
```

The verifier computes each complete frame before it splits the input.
It sends the same key, payload, expected bytes and neighboring bytes to
each implementation. The interpreter and native executable passed 493
cases each. Both calls in `apply` resolved to `zzAluLib_core_bytes_xorCycle`
at `src/library/bytes.alu:49`. Line 8 of `mask.alu` passes a local
array with four runtime key bytes.
The generic call exercised key lengths 1, 3 and 5.
The verifier puts only an isolated temporary directory on the
interpreter's tool search path. A native build would fail to find
the toolchain. See the [run dispatch](../../src/adr_0058_tooling_defaults.rs)
for the native service check.

Each separately linked object passed 490 four-byte cases. These include
the [Hello vector](../../tests/library/codecs.alu), all four key rotations
at lengths 0 through 65 and 16,383 through 16,385, a split at 16,384,
a split at five and a new frame. The [object check](../../scripts/masking/verify.c)
varies both alignments, compares the prefix, suffix and key, then repeats
each call with inaccessible pages immediately after the payload and key.

Four faulty objects failed. A one-byte phase shift and a suffix write
failed on `Hello`. Substituting key byte 2 for lane 11 failed at length
12. Skipping the last store when the length modulo 16 was 15 failed
at length 15. The driver stopped before timing that object.

## Kernel results on arm64 macOS

The [raw run](../../scripts/masking/arm64-macos.json) records 81 samples
at `6c30af83`. The archive replaces local tool paths with `python3` and
`$ALUNAN`. The debug compiler emitted C. Apple Clang 21.0.0 compiled
each object at `-O2` for the same Apple M5 Max. The machine had 18
logical CPUs and a one-minute load average of 19.5.

For each length and variant, the [timed loop](../../scripts/masking/bench.c)
ran in nine fresh processes. Each variant ran first three times.
After 256 warmup calls, each process masked at least 256 MiB on the
same buffer in an odd number of calls. Both addresses were one byte
past a 16-byte boundary. The process checked every output byte after
timing. Rates count decimal gigabytes of payload per second.

| 16,384 bytes per call | Median wall GB/s | Wall range | Median CPU GB/s | CPU range |
| --- | ---: | ---: | ---: | ---: |
| Generated C | 1.24 | 0.41 to 1.32 | 1.27 | 1.24 to 1.37 |
| Scalar C | 3.68 | 2.25 to 4.26 | 3.83 | 3.65 to 4.36 |
| Four-byte C | 56.50 | 48.08 to 59.16 | 57.55 | 53.90 to 62.68 |

The specialized loop led at all three lengths. In round eight,
generated C took 652 ms of wall time and 214 ms of process CPU time
for the 16,384-byte case. Keep both clocks when the host is busy.
In a separate 4 GiB run of the same generated object, macOS `sample`
found 750 of 751 samples inside `alunan_xor4`. Its scalar loop compares
the previous offset with four before selecting the next key byte.

The archive separates one `dump-c` invocation, object compilation and
linking. The dump includes checking. Each compilation includes
optimization and object emission. These single observations cannot
estimate an edit cycle. The hot buffer excludes copying, entropy,
framing and socket I/O. It gives no estimate of CPU saved per frame
in either WebSocket program. Use the specialized C result as the
comparison for future objects on this workload.
