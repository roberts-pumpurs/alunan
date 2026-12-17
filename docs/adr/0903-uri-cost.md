# 0903. Reduce proof work in the IPv6 parser

## Question

Why does the WebSocket server accept `Host: [::ffff:192.0.2.255]`
and reject `Host: [::ffff:192.0.2.256]`?

```sh
rg -n 'fn connection|acceptUpgrade\(' examples/websocket/src/bin/server.alu
rg -n 'fn headers|fields.record|requestField|validHttpHost' examples/websocket/src/handshake.alu
rg -n 'fn (validHttpHost|literal|ipv6|group|ipv4|octet|decimal)' src/library/uri.alu
```

Follow `connection` through `acceptUpgrade` and `headers`.
For a server request, `UpgradeHeaders.record` passes the trimmed
field to `requestField`. The [host check](../../src/library/uri.alu)
passes the bytes inside the brackets to `literal`. A dotted tail
counts as two IPv6 groups. Each octet must pass `decimal` with
a limit of 255.

## Decision

Test `start < i` before slicing a group at a colon. Test
`start < data.len()` before slicing the final group. The old
parser tested equality first and took each slice in the other branch.
The new order puts the bound next to the read and removes a nested
branch for empty groups.

Both indices start at zero. Each iteration advances `i` by one.
A colon also moves `start` to that next position. This keeps
`start <= i` at the loop head and `start <= data.len()` at exit.
Readers need that invariant to see why the other branches mean
equality. The parser skips the first colon of a leading `::`.
An empty group at any later colon marks compression, which can
occur only once. A trailing colon still requires a preceding colon.

The [checker](0061-constraint-checking.md) asks one combined
question about the indices, slices and arithmetic in `ipv6`.
Changing the branches changes the constraints in that query.
The trace gives a cost for the whole query. It cannot attribute
the savings to an individual bound. The [work limit](0177-proof-work.md)
and all parser checks stay in place.

## Cold proof work

The locked server used 975,514 fewer Z3 resource units. The change
came entirely from `ipv6`. The other 61 functions kept their work
counts. Both compilers proved the IPv6 query on the first attempt.

| Scope | Queries per build | Baseline units | Candidate units | Reduction |
| --- | ---: | ---: | ---: | ---: |
| `ipv6` | 1 | 4,396,850 | 3,421,336 | 22.19% |
| Server | 65 | 10,508,952 | 9,533,438 | 9.28% |

Use the cold row of each `--trace` run. Sum `work` across functions.
The [driver](../../scripts/check-cost/measure.py) keeps the last
cumulative count for each function. Both compilers reused all 62
arithmetic proofs on unchanged input. Changing `n < 2` to `n <= 1`
in `handshake.alu` reran only `line`, one query at 8,928 units.

## Paired checks

Cold CPU time fell in all five pairs. The median fell by 225 ms.
Cold wall times overlapped, and the 500 ms cold check target remains
open. Neither warm case ran the IPv6 proof. The private edit took
1,964 ms in one baseline run. The trace gives no reason to credit
the parser for faster warm checks.

All [30 timed checks](../../scripts/uri-cost/pairs.jsonl) succeeded.
Both compilers rejected the unsafe guard `n < 1` and accepted the
repair. Diagnostics and status matched clean replays. Times are in
milliseconds. With five trials per row, the maximum is the nearest
rank p95. Peak memory is the largest resident set in MiB.

| Check | Compiler | Wall median | Min | Max | CPU median | Min | Max | Peak MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold | Baseline | 4,970.18 | 3,249.30 | 6,153.50 | 2,691.06 | 2,599.90 | 2,865.67 | 118.42 |
| Cold | Candidate | 3,869.11 | 3,298.02 | 5,568.90 | 2,465.92 | 2,392.72 | 2,571.26 | 105.66 |
| Unchanged | Baseline | 37.65 | 26.92 | 200.37 | 23.07 | 22.73 | 35.88 | 22.28 |
| Unchanged | Candidate | 26.64 | 23.01 | 29.10 | 21.81 | 20.64 | 22.74 | 22.25 |
| Private edit | Baseline | 98.90 | 62.38 | 1,964.22 | 41.06 | 36.45 | 157.51 | 62.06 |
| Private edit | Candidate | 41.62 | 36.47 | 57.37 | 33.91 | 32.05 | 36.74 | 61.44 |

## Optimized parser runtime

The [runtime driver](../../scripts/uri-cost/runtime.py) builds the
[same caller](../../scripts/uri-cost/runtime.alu) with both compilers.
Apple Clang 21.0.0 compiled the generated C with `-O2`. Each process
checks eight hosts a million times each. Four valid and four invalid
arguments alternate. A wrong answer fails the run. The
[five pairs](../../scripts/uri-cost/runtime.jsonl) include process
startup and argument access. They exclude compilation.

| Workload | Compiler | Wall median | Min | Max | CPU median | Min | Max |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Runtime | Baseline | 478.30 | 315.81 | 677.08 | 195.19 | 191.29 | 196.69 |
| Runtime | Candidate | 503.24 | 352.23 | 568.00 | 193.22 | 192.71 | 205.55 |

The ranges overlap for both measures. This run found no measurable
runtime regression on these eight inputs. It does not measure
WebSocket throughput or latency.

## Behavior checks

The [corpus](../../scripts/uri-cost/parity.py) sends length-prefixed
bytes through [`validHttpHost`](../../scripts/uri-cost/parity.alu).
It moves `::` through every gap in zero to nine groups, with and
without an IPv4 tail. It also deletes bytes, inserts separators
and substitutes every byte value at each position in four seeds.
The length prefix preserves embedded NULs and limits hosts to 255 bytes.

Python's `ipaddress.IPv6Address` supplies the expected result for
the bytes inside the brackets. The [URI rules](0167-websocket-upgrades.md)
exclude scope IDs, so the oracle rejects a percent sign first.
Six explicit cases cover ports and brackets.

Both builds agreed on all 11,639 hosts and accepted 602.
In a separate mutation of the baseline, allowing eight explicit
groups with `::` made the corpus fail on
`[::aBcD:0:ffff:0000:1:2:255.255.255.255]`.
The corpus covers a finite set. The loop invariant also applies
to longer inputs.

## Measurement conditions

The two release builds used `18b0b160e14898f76312720a7308d55238ac34bf`
and `578136da2d1a6f40d69dbc4eea70ffb875175cf7`. Only the URI source
changed in the compiler. Both used the locked WebSocket tree
`0dd41a74cdd2c426d135721403db1859f13a619d`. The host was an Apple
M5 Max with 18 logical CPUs and 48 GiB of RAM on macOS 27.0.1.
Rust and Cargo 1.99.1 ran with one build job. A temporary Cargo
override linked the [same Z3 5.4.1 archive](0800-application-build-phases.md#measurement-environment).
Python 3.14.7 ran both drivers.

The [check driver](0902-websocket-checking.md#workload) uses a new
home per cold trial and a fresh process for every check. It leaves
the filesystem cache alone and alternates the order of the compilers
between rounds. Other jobs shared the machine without CPU pinning.
The one-minute load average was 38.00 before the timed checks and
30.05 afterward. The separate traces do not contribute to the timings.

## Reproduce the comparison

Use Python 3.11 or later and the locked Cargo dependencies. Run at
the repository root. Build both compilers because the compiler embeds
the library. The [driver](../../scripts/check-cost/measure.py) takes
the same locked package from the extracted baseline for both.

```sh
set -eu
mkdir -p target
work=$(mktemp -d "$PWD/target/uri-cost.XXXXXXXX")
git archive 18b0b160e14898f76312720a7308d55238ac34bf | tar -xf - -C "$work"
cargo build --manifest-path "$work/Cargo.toml" --target-dir "$work/target" \
    --locked --offline --release -j1
before="$work/before"
cp "$work/target/release/alunan" "$before"
git show 578136da2d1a6f40d69dbc4eea70ffb875175cf7:src/library/uri.alu > "$work/src/library/uri.alu"
cargo build --manifest-path "$work/Cargo.toml" --target-dir "$work/target" \
    --locked --offline --release -j1
after="$work/target/release/alunan"
python3 -B "$work/scripts/check-cost/measure.py" --trace "$before" "$after" > "$work/trace.jsonl"
python3 -B "$work/scripts/check-cost/measure.py" "$before" "$after" > "$work/pairs.jsonl"
python3 -B scripts/uri-cost/parity.py "$before" "$after"
python3 -B scripts/uri-cost/runtime.py "$before" "$after" > "$work/runtime.jsonl"
```
