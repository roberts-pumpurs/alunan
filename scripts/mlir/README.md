# Run the paired C and MLIR benchmarks

Which loop did the C and MLIR mask benchmarks time? The C adapter calls
`xorCycle` from [the masking fixture](../masking/mask.alu). MLIR specializes
the four-byte call in [the codec test](../../tests/library/codecs.alu).
[The driver](compare.py) compares both checked definitions, including
the source locations. It ignores the function number because each
program assigns its own. A change to the loop stops the comparison.

Use arm64 macOS, the [pinned LLVM and MLIR tools](../../docs/adr/0900-checked-mask-mlir.md#how-to-check-the-translation)
and Apple Clang. Run from the repository root with a release compiler
built from the same checkout. Pick a fresh output directory for each run.

```sh
export ALUNAN="$PWD/target/release/alunan"
python3 -B scripts/mlir/compare.py target/paired
python3 -B scripts/mlir/test_lower.py < target/paired/kernel/checked.dump
```

Read the final verification line before comparing timings. It confirms
that both reports name the same Git commit and compiler digest and that
the mask benchmark used the freshly built object. A failed run can leave
partial files. The driver records the current commit. It cannot detect
every local edit or tell which sources produced a supplied compiler.

| File under the output directory | What to compare |
| --- | --- |
| `kernel/checked.dump` and `caller.dump` | Search for `fn zzAluLib_core_bytes_xorCycle` and follow the loop to its byte store. |
| `build.jsonl` and `check.jsonl` | Mask lowering and object costs, followed separately by the reference checks and the wrong-phase case. |
| `mask/results.json` | Payload rates on one hot buffer for generated C, scalar C, specialized C and MLIR. The link measurements exclude the separate MLIR build. |
| `scalar/report.json` | Interpreter results, C and MLIR builds, image sizes and alternating process timings per input. The object driver includes its nested steps. Count them only once. |

The [mask checks](../../docs/adr/0801-websocket-mask.md) compare payload bytes
before timing. The [scalar checks](../../docs/adr/1304-indexed-scan.md) compare
exit status and both streams. Scalar times include process startup. Mask
rates exclude it. Neither measures WebSocket traffic or a complete task run.
