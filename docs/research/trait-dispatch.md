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

## Which helpers need concrete copies?

The first implementation at `f68f4f2` specialized every generic helper
for every implementation of its bound. The [scaling test](pilot/trait_instances.py)
generates N helpers and N implementations, then calls one helper with
one receiver type. Each helper and method still needs checking.
Only one concrete helper needs code.

Run the following on macOS with the Rust toolchain from the main build.
The script checks execution, counts functions in `dump-ir` and takes
the median of seven separate `check` invocations. Elapsed time includes
launch of `/usr/bin/time -l`. Peak RSS comes from that command.

```sh
old=$(mktemp -d)
git archive f68f4f2 | tar -xf - -C "$old"
(cd "$old" && uv run --no-project --with cmake cargo build --locked --release)
cargo build --locked --release
python3 docs/research/pilot/trait_instances.py "$old/target/release/alunan" target/release/alunan
```

| N | Strategy | Functions | Median ms | Peak RSS bytes |
| ---: | --- | ---: | ---: | ---: |
| 1 | Every pair | 4 | 4.92 | 12,288,000 |
| 1 | Called pairs | 4 | 4.86 | 12,173,312 |
| 16 | Every pair | 289 | 5.19 | 13,467,648 |
| 16 | Called pairs | 34 | 5.20 | 12,795,904 |
| 64 | Every pair | 4,225 | 9.09 | 22,740,992 |
| 64 | Called pairs | 130 | 5.27 | 13,565,952 |
| 128 | Every pair | 16,641 | 20.80 | 49,266,688 |
| 128 | Called pairs | 258 | 5.84 | 14,303,232 |

Queue a specialization when lowering finds a call with a concrete
receiver. Forwarding through another helper adds the next pair to the
queue. Repeated calls reuse the same copy. This keeps checks for unused
methods and removes the quadratic cost in this sparse workload. If the
program uses every combination, it can still require N squared copies.
