# 0902. Measure repeated arithmetic checks in the WebSocket server

## Question

Why does a cold server check ask Z3 twice about the same SHA-1 slices?

```sh
rg -n 'fn connection|acceptUpgrade\(' examples/websocket/src/bin/server.alu
rg -n 'headers\(|requestField|Sec-WebSocket-Key|digest\(|sha1\(' examples/websocket/src/handshake.alu
rg -n 'fn compress|schedule =|tail =|h\.compress' examples/handshake-digest/src/lib.alu
rg -n 'let bad =|target_bounds|combined|fn work' src/adr_0061_constraint_checking.rs
```

Follow `connection` through `acceptUpgrade` and the header parser.
For a valid client key, `requestField` calls `digest`. The
[hash function](../../examples/handshake-digest/src/lib.alu) compresses the first
64 bytes of a 128-byte tail. It also compresses the second half
when the padding needs two blocks.

## Cold profile

At `5d945f516052950bbe3ada1a481089aa5456e2cb`, the
[checker](0061-constraint-checking.md) first lets Z3 choose the
maximum word value and array lengths for a loop. A shorter tail can
violate a slice bound. The checker then asks about the same operations with
the declared lengths and target width. Only an unsatisfiable query
rules out every violation in the group.

The locked server trace had 62 arithmetic cache misses and 65 queries.
Three symbolic queries found possible violations. Each target query
proved the group safe.

| Function | First query, Z3 units | Cumulative units after retry |
| --- | ---: | ---: |
| `sha1` | 183,947 | 1,339,942 |
| `Frame.sendClient` | 35,928 | 227,772 |
| `Digest.compress` | 31,002 | 59,031 |

The three initial queries accounted for 250,877 of 10,508,952 units,
or 2.4%. The trace reports cumulative work within each function.
Sum the last count per function to avoid counting the first query
twice. The largest query, `ipv6`, used 4,396,850 units and succeeded
on the first attempt. Resource counts measure solver work. They
exclude parsing, cache access and time waiting for a CPU.

## Decision

Keep the symbolic query first for loops. A fixed array slice with a
positive constant end can still have a proof that works for every
array length. The guard that supplies that proof can come from a read
contract in another declaration.

The experiment at `7afb69f403a278b21e29b7fc1dc19e8c165a14e5` sent
a whole group directly to the target query if it contained such a
slice. This removed the first query in `sha1` and `Frame.sendClient`.
Their new totals were 1,274,054 and 216,009 units. The target queries
themselves cost more when they ran first. All 60 other functions kept
the same work counts, including the retry in `Digest.compress`.

The cold check went from 65 to 63 queries and from 10,508,952 to
10,431,301 units. Saving 77,651 units, or 0.74%, did not justify
rejecting a valid program.

### Counterexample

```sh
rg -n 'fn read|n <= into.len|fn search|Input.read|pending holds' examples/grep.alu
```

In a private copy of [grep](../../examples/grep.alu), insert this line
immediately before the comment that starts with `pending holds`.

```alunan
        if n == 1 && matches(&chunk[0..1], pattern) { found = true; }
```

Follow `n` back to `Input.read`. The return contract gives
`n <= chunk.len()`. The guard proves the slice fits even if the
solver can choose the length of `chunk`. The baseline proved `search`
in 492,829 units. The experiment fixed the length at 8,192 and used
all 16 million units. It exited 2 with an inconclusive slice check.
The individual checks had no budget left. All 178 incremental tests
passed on both compilers.

## Workload

The [driver](../../scripts/check-cost/measure.py) copies the locked
package and starts a fresh process for each
`alunan check --locked --bin server`. Each cold check has a new home
directory. The unchanged and edited checks keep that home. The driver
leaves the system file cache alone. Wall time includes startup and exit.
The driver also records user plus system CPU time and peak resident
memory for each child.

In [line](../../examples/websocket/src/handshake.alu), changing
`n < 2` to `n <= 1` preserves the guard before `into[n - 2]`.
Changing it to `n < 1` allows subtraction at one. With cached successes
present, the checker must exit 2 and report the unsafe subtraction.
Restoring `n <= 1` must succeed. The driver compares status and both
output streams across compilers and with clean checks of each edit.
These replays and the separate `--trace` run stay outside the timings.

## Measurement environment

The Git tree ID was `3f3b083f61a09db684ed4d35c6de72b5d8f75954`
for `examples/websocket`. The host was an Apple M5 Max with 18 logical
CPUs and 48 GiB of RAM on macOS 27.0.1 build 26A434. The checker ran
on the native arm64 target without CPU pinning. Other jobs shared the
machine. Five [baseline samples](../../scripts/check-cost/baseline.jsonl)
ranged from 2.88 to 5.02 seconds cold and consumed 2.55 to 2.69 CPU
seconds.

Cargo 1.99.1 and Rust 1.99.1 used the locked release profile with one
Cargo job. A temporary Cargo override linked the same static Z3 archive
as [ADR 0800](0800-application-build-phases.md#measurement-environment).
The [16 million unit limit](0177-proof-work.md) applies per function.
The server manifest requests no Lean jobs. These checks cover neither
native compilation nor WebSocket traffic.

## Paired checks

The [30 samples](../../scripts/check-cost/pairs.jsonl) cover five
rounds. The baseline ran first in odd rounds and second in even rounds.
The first three measurements give elapsed time in milliseconds.
The last two give median CPU time and maximum resident memory.
With five samples the nearest rank p95 equals the maximum.

| Check | Compiler | Median | Min | p95 | CPU ms | Peak MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Cold | Baseline | 3,094.86 | 3,015.41 | 4,279.44 | 2,650.39 | 123.70 |
| Cold | Experiment | 3,834.41 | 3,021.10 | 4,812.09 | 2,638.30 | 121.62 |
| Unchanged | Baseline | 24.45 | 22.69 | 27.21 | 20.11 | 22.12 |
| Unchanged | Experiment | 32.94 | 22.13 | 43.91 | 20.90 | 22.09 |
| Private edit | Baseline | 35.39 | 34.52 | 38.37 | 32.12 | 61.56 |
| Private edit | Experiment | 42.94 | 34.69 | 53.18 | 32.40 | 61.53 |

These samples establish no speedup. The cold medians differ by less
than the variation within each compiler. The one-minute load average
was 29.55 at the start and 27.24 at the end on 18 logical CPUs.
Both compilers reused all 62 arithmetic proofs on unchanged input.
After the private edit they reused 61 and reran only `line`.
All 30 commands succeeded. The bad edit and repair matched their
clean replays on both compilers.

## After packaging Base64

At `16c415c1`, [five release trials](../../scripts/check-cost/packaged.jsonl)
on the same busy Mac used the locked server and its Base64 dependency.
Median wall times were 2,481 ms cold, 20 ms unchanged and 31 ms after
the private edit. The driver verified the bad edit and repair against
clean checks. A separate trace reported 62 cold reruns, 62 unchanged
reuses and 61 reuses after the edit. The only fresh proof was `line`.
The guarded grep edit passed with 492,829 units.

The cold check still needed 65 queries and 10,508,952 units.
[`ipv6`](../../src/library/uri.alu) accounted for 4,396,850 units.
Compare `work` for this function in the trace before attributing time
to WebSocket framing. Machine load varied between revisions.

## Repeat the profile

Use Python 3.11 or later on macOS or Linux. The compiler builds need
the locked Cargo dependencies available offline. Run these commands
at the repository root. The driver copies the package from the current
checkout. Use the script and package at `23fc4cb3` to repeat these inputs.

```sh
set -eu
mkdir -p target
work=$(mktemp -d "$PWD/target/check-cost.XXXXXXXX")
git archive 5d945f516052950bbe3ada1a481089aa5456e2cb > "$work/source.tar"
tar -xf "$work/source.tar" -C "$work"
cargo build --manifest-path "$work/Cargo.toml" --target-dir "$work/target" \
    --release --locked --offline -j1 --bin alunan
before="$work/before"
cp "$work/target/release/alunan" "$before"
python3 -B scripts/check-cost/measure.py "$before" > "$work/baseline.jsonl"
python3 -B scripts/check-cost/measure.py --trace "$before" > "$work/trace.jsonl"
```

To repeat the rejected experiment, replace only the checker in the
private copy. The second compiler argument also accepts a future
candidate built for the same target.

```sh
checker=src/adr_0061_constraint_checking.rs
git show "7afb69f403a278b21e29b7fc1dc19e8c165a14e5:$checker" > "$work/$checker"
cargo build --manifest-path "$work/Cargo.toml" --target-dir "$work/target" \
    --release --locked --offline -j1 --bin alunan
after="$work/target/release/alunan"
python3 -B scripts/check-cost/measure.py "$before" "$after" > "$work/pairs.jsonl"
python3 -B scripts/check-cost/measure.py --trace "$before" "$after" > "$work/traces.jsonl"
```

To reproduce the grep failure with the same two compilers, compare
the `proof search` lines. The second command should exit 2.

```sh
awk '/pending holds/ {print "        if n == 1 && matches(&chunk[0..1], pattern) { found = true; }"} 1' \
    "$work/examples/grep.alu" > "$work/guard.alu"
HOME=$(mktemp -d "$work/home.XXXXXXXX") "$before" check --trace "$work/guard.alu"
HOME=$(mktemp -d "$work/home.XXXXXXXX") "$after" check --trace "$work/guard.alu"
```
