# Choosing trait dispatch

[ADR 0006](../adr/0006-traits-and-effects.md) distinguishes a method
selected by a type from a request handled by the enclosing computation.
Should a known matcher still pass a function pointer into a scan?

Run `python3 docs/research/pilot/dispatch.py` on arm64 macOS. The
[experiment](pilot/dispatch.py) compiles two C implementations with
Apple Clang 21.0.0 at `-O2`. Both check the first and last byte of
65,536 fixed 32-byte lines against 128 needles. A Python loop checks
the total independently. Each run found 65,557 matches.

The table reports median CPU time over seven processes per configuration.
I alternated the order and measured the Mach-O `__text` section. The
second pair disables inlining of the scan helper in both versions.

| Scan | Dispatch | Median CPU ms | Code bytes | Indirect call sites |
| --- | --- | ---: | ---: | ---: |
| Inlining allowed | Direct | 4.297 | 1,652 | 0 |
| Inlining allowed | Pointer | 4.478 | 1,652 | 0 |
| Separate helper | Direct | 3.788 | 1,568 | 0 |
| Separate helper | Pointer | 11.996 | 412 | 1 |

Clang removed the indirect call when it could inline the scan. Timings
varied enough that the first two rows give no reason to prefer either.
With a separate helper the shared loop saved 1,156 code bytes but took
about three times as long. The input uses very cheap matchers. A search
that spends more time inside each method could show a smaller difference.

Choose direct calls when the receiver type is known. Keep effect handlers
as separate arguments. The compiler can trace both choices without a
runtime comparison of receiver types. Check the generated program with

```sh
cargo build --locked
target/debug/alunan build tests/programs/matcher-view.alu -o target/alu-view
target/alu-view aa
target/alu-view ab
xcrun size -m target/alu-view
xcrun otool -tv target/alu-view
```

This Alunan program uses a command-line argument so the compiler cannot
predict the match. The first run printed `aa` and the second printed
nothing. Its code occupied 292 bytes with zero `blr` instructions.
The whole executable occupied 33,568 bytes. This check covers the
generated call shape. The timing table measures the C model.
