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

## First-attempt source edits

Two independent Codex sessions ran [the same three tasks](pilot/edit-task.txt)
at `623a707` without compiler feedback or the parent conversation.
Each reader used one command to read three files.

```sh
cat examples/grep.alu examples/line.alu tests/programs/owned-result.alu
```

Both readers submitted [identical edits](pilot/attempts.patch). Each
passed all three checks on the first attempt. I ran each submission
separately, then replayed the saved patch in a temporary directory.

| Edit | First attempts passed | What the scorer checks |
| --- | ---: | --- |
| Limit pattern length | 2 of 2 | Both engines accept lengths 1 and 16 and reject 0, 17 and a newline with the original diagnostic. |
| Replace the writer | 2 of 2 | The interpreter returns status 2 and reports a broken pipe on a match. A miss returns 1 without a diagnostic. |
| Return after acquisition | 2 of 2 | A four-byte message returns status 3 without output. The native host checks one request and one release, or zero releases on failed allocation. |

Both readers pointed out that the producer always returns four bytes
on success. The original task therefore gives the new branch no passing
case. The existing [owner tests](../../tests/programs/owned-result.alu)
cover the ordinary successful write. The readers also noted that the
preserved diagnostic omits the new length limit.

To replay the sample or score a new directory of attempts, run the
[scorer](pilot/edits.py) from the repository root.

```sh
cargo build --locked
python3 docs/research/pilot/edits.py
# For new attempts, supply directories containing guard.alu, handler.alu and release.alu.
python3 docs/research/pilot/edits.py /path/to/attempts
```

The prompt names the files and each edit touches one function. This
sample measures local edits with known starting points. It gives no
estimate of how often readers can find an unfamiliar contract across
files. For a follow-up, omit file names and vary the producer's output.

## Checking fixed arrays without loops

The [imported partition caller](../../tests/programs/split-result-import.alu)
writes six bytes before it splits an eight-byte array. The symbolic
query allows a shorter array, so it finds a possible violation. The
original checker then repeated the symbolic and target queries for
individual sites. The trace showed 27 arithmetic queries across the
two functions.

I compared the original checker at `75a81e0`, a [second combined
query](pilot/retry-target.patch) using the target bounds after a
symbolic failure, and a direct target query for functions without
cycles. The [driver](pilot/target_proofs.py) rotates compiler order
and gives each command a new home directory. Each cell gives the
median of seven checks in milliseconds and the arithmetic query count
from a separate trace on arm64 macOS.

| Program | Original | Combined retry | Direct for acyclic graphs |
| --- | ---: | ---: | ---: |
| Imported split | 209.05 / 27 | 39.40 / 3 | 15.93 / 2 |
| Local split | 257.14 / 30 | 45.92 / 4 | 18.66 / 3 |
| Fixed widths | 22.35 / 5 | 22.00 / 5 | 21.50 / 5 |
| Loop progress | 43.41 / 3 | 43.15 / 3 | 42.62 / 3 |
| Grep | 379.51 / 3 | 380.24 / 3 | 378.79 / 3 |
| Rejected u32 overflow | 10.91 / 2 | 10.93 / 2 | 8.28 / 1 |
| Rejected ticket index | 15.15 / 2 | 15.14 / 2 | 9.13 / 1 |

Use the direct target query on acyclic graphs. Keep symbolic bounds
for functions with loops so Spacer can infer invariants without
unrolling the loop to its capacity. Both paths still require an
unsatisfiable query for every accepted obligation. A failed combined
query still leads to individual diagnostics. The original and selected
compilers returned identical statuses and diagnostic bytes on 438
checked-in programs.

To repeat the comparison, run these commands from the repository root.
Use the CMake environment described in the [checklist](../implementation.md)
if needed.

```sh
work=$(mktemp -d)
git archive 75a81e0 | tar -xf - -C "$work"
(cd "$work" && cargo build --locked --release && cp target/release/alunan original)
patch -d "$work" -p1 < docs/research/pilot/retry-target.patch
(cd "$work" && cargo build --locked --release && cp target/release/alunan retry)
cargo build --locked --release
python3 docs/research/pilot/target_proofs.py "$work/original" "$work/retry" target/release/alunan
python3 docs/research/pilot/target_proofs.py --corpus "$work/original" target/release/alunan
```

### Retrying loops with fixed arrays

The [codec fixture](../../tests/library/codecs.alu) took 46 queries
with the debug compiler at `20e76fc`. Retrying the group at the target
bounds in loops with fixed arrays reduced that to 19. The SHA-1
function accounted for 23 queries before the change and two after.
On arm64 macOS the median of seven fresh checks fell from 2603 ms
to 1449 ms. The [driver](pilot/target_proofs.py) alternated the
compilers. Its `--corpus` comparison found identical exit statuses
and diagnostics across 538 programs.

Retrying every loop cost the matcher its diagnostic. In
`reject_unsafe_edits_to_the_real_loop`, removing the early return
allows the last increment to overflow. The combined target query
spent 4.92 seconds of the five-second budget and the checker then
reported an inconclusive subtraction. Restricting the retry to
functions with fixed arrays restored the diagnostic at `start += 1`.

## Finding and editing code across imports

Two independent Codex sessions received the [same three tasks](pilot/import-task.txt)
at `18e45e4`. Neither saw the parent conversation or compiler feedback.
The prompt gave the directory and operation names. The readers had to
find the files. Both began with a search like this one.

```sh
rg -n 'reportLine|\bpartition\b|PendingClose\.retry|WorkError\.Partial' tests/programs
```

The [first reader](pilot/import-one.patch) ran three searches and
read ten Alunan files in full. The [second reader](pilot/import-two.patch)
ran six searches and read thirteen. Both found the same seven files
for the three edits. The other files provided examples of checked
addition, subtraction, matching and boolean guards. The submitted
patches differed only in the binding for the successful sum.

| Edit | Declarations followed | First attempts passed |
| --- | --- | ---: |
| Accept uppercase A | `main`, `reportLine`, `selected`, `startsWithA` | 2 of 2 |
| Return the last bytes first | `main`, `partition`, `AtMost` | 2 of 2 |
| Compute a ticket and change the double failure status | `main`, `shutdown`, `openDatabase`, `Database.close`, `PendingClose.retry` | 2 of 2 |

Both readers questioned whether the checker could prove
`n - (n - mid) == mid` through a local variable. Both programs passed
that check. The scorer ran each first attempt and replayed the saved
patches. It checked empty and full splits, a three-byte database in
place of the four-byte example, all four work and close outcomes,
and failed allocations under sanitizers. To exercise overflow it
substituted the largest `usize` at the size binding.

Run `cargo build --locked` and `python3 docs/research/pilot/import_edits.py`.
For a new attempt, pass its directory as an argument. The overflow
probe expects the size binding used by these two readers.

This sample covers three small edits with named operations. It does
not measure discovery from an error report or compare different models.
