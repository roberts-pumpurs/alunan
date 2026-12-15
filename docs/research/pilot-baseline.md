# First native grep measurements

I measured commit `9886c4d` on an Apple M4 Pro running macOS 27.2.1.
[The script](pilot/measure.py) builds the unchanged [pilot](../../examples/grep.alu)
and three commands with the same nested search loop and 8192-byte reads.
It checks bytes and status on five inputs, including a million-byte prefix,
before timing each command. The comparison programs handle valid patterns.
They omit the pilot's diagnostics and injected failures.

```sh
cargo build --locked --release
nix shell nixpkgs#zig nixpkgs#go -c python3 docs/research/pilot/measure.py
```

The compiler occupied 26,237,472 bytes. It used Apple Clang 21.0.0,
SDK 27.2 and C11 at `-O2`. I used Rust 1.96.1 at `opt-level=2`,
Go 1.27.4 with its default optimizer and Zig 0.17.1 with
`-O ReleaseSafe -lc`. The Alunan executable links only libSystem.

## Build time and file size

Each build column records one wall time in milliseconds, including linking.
The first build used a fresh output directory and empty Go and Zig caches.
Installed toolchains, the OS file cache and the Rust standard library
were already available. The edit restricts the inner search to start
position zero. The script runs the prefix cases after rebuilding.
File sizes use `xcrun strip -x` before the edit.

| Source | First build, ms | Unchanged, ms | Prefix edit, ms | Stripped bytes |
| --- | ---: | ---: | ---: | ---: |
| Alunan | 715.00 | 718.43 | 668.47 | 50,504 |
| [Rust](pilot/search.rs) | 119.43 | 120.14 | 111.47 | 373,656 |
| [Go](pilot/search.go) | 1,219.49 | 41.75 | 83.62 | 2,042,664 |
| [Zig](pilot/search.zig) | 5,685.71 | 4,468.25 | 4,823.27 | 403,016 |

Alunan repeated all checks on each invocation at this revision.
The Go standard library built into the fresh cache on the first run.
These single observations are sensitive to toolchain startup and cache
state. Use repeated runs before choosing a build time target.

## Runtime

Each command searched 32 MiB for `ark`. Every line consisted of 127
copies of `x` and a line feed. All commands wrote zero bytes and exited
with status 1. The table gives the median of seven runs after one warmup.
A separate invocation of `/usr/bin/time -l` measured peak resident bytes.

| Command | Median, ms | Peak RSS, bytes |
| --- | ---: | ---: |
| Alunan | 30.21 | 1,736,704 |
| Rust | 30.64 | 1,966,080 |
| Go | 32.19 | 4,358,144 |
| Zig | 35.19 | 1,802,240 |
| System grep with `LC_ALL=C grep -a -F` | 12.00 | 1,179,648 |

The workload isolates the no-match path on short lines. It says little
about the cost of output, partial matches or growing long lines.
[Native allocation tests](../../tests/native_grep.rs) measure requests
separately. A complete four-byte line needs zero requests. Reading that
line one byte at a time takes three requests for capacities 1, 2 and 4.
The [instrumented host](../../tests/native_host.c) checks the number of
releases before each diagnostic.

## Arithmetic proof cost

I added timing around each Z3 query and the whole check, then ran
`target/release/alunan check examples/grep.alu --trace` on the same
machine. The first run made 12 queries in 682 ms out of 696 ms.
Proving the increment at bytes 2222..2229 took 278 ms by itself.

I kept the same graph rules and asked whether *any* operation in a
function could violate its bound. Proving the disjunction impossible
took three queries for the pilot, one per function with arithmetic
obligations. The check took 290 ms, including 103 ms for `search` and
175 ms for `matches`. These are single runs. For a reproducible
comparison, remove the `if checks.len() > 1` block in
[the checker](../../src/adr_0061_constraint_checking.rs), rebuild and
repeat the trace with an empty cache.

Keep the combined query for valid functions. When it cannot prove
every bound, check each site separately to identify the failing
operation. The combined query and all retries share five seconds per
function. A timeout rejects the program. The limit bounds solver work
approximately because Z3 can return after its timeout.

## Reusing successful proofs

Run `cargo build --locked --release` then `python3 docs/research/pilot/proofs.py`.
The [script](pilot/proofs.py) starts each sequence with a separate home
directory. Each invocation launches a new compiler. The third invocation
restricts the search to a prefix. It reruns the proof for `matches`
and reuses those for `main` and `search`.

The following medians cover seven sequences on the same M4 Pro with
combined queries enabled. They include process startup. A build also
invokes Clang and links the executable.

| Command | Empty cache, ms | Unchanged, ms | Prefix edit, ms |
| --- | ---: | ---: | ---: |
| `check` | 273.65 | 4.56 | 82.65 |
| `build` | 341.37 | 67.09 | 146.57 |

One separate run of `/usr/bin/time -l` measured peak checker RSS of
58,130,432 bytes with an empty cache and 12,173,312 on repeat.
Keep successful arithmetic proofs on disk. The remaining 4.56 ms
includes fresh parsing, name resolution, lowering, effect, ownership
and termination checks. Measure larger programs before persisting
any of those results.
