# 0902. Measure repeated arithmetic checks in the WebSocket server

## Question

Why does a cold server check ask Z3 twice about the same SHA-1 slices?

```sh
rg -n 'fn connection|acceptUpgrade\(' examples/websocket/src/bin/server.alu
rg -n 'headers\(|requestField|Sec-WebSocket-Key|digest\(|sha1\(' examples/websocket/src/handshake.alu
rg -n 'fn compress|schedule =|tail =|h\.compress' src/library/sha1.alu
rg -n 'let bad =|target_bounds|combined|fn work' src/adr_0061_constraint_checking.rs
```

Follow `connection` through `acceptUpgrade` and the header parser.
For a valid client key, `requestField` calls `digest`. The
[hash function](../../src/library/sha1.alu) compresses the first
64 bytes of a 128-byte tail. It also compresses the second half
when the padding needs two blocks.

## Cold profile

At `5d945f516052950bbe3ada1a481089aa5456e2cb`, the
[checker](0061-constraint-checking.md) first lets Z3 choose the
word width and array lengths for a loop. A shorter tail can violate
a slice bound. The checker then asks about the same operations with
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

The three first queries accounted for 250,877 of 10,508,952 units,
or 2.4%. The trace reports cumulative work within each function.
Sum the last count per function to avoid counting the first query
twice. The largest query, `ipv6`, used 4,396,850 units and succeeded
on the first attempt. Resource counts measure solver work. They
exclude parsing, cache access and time waiting for a CPU.

## Workload

The [driver](../../scripts/check-cost/measure.py) copies the locked
package and starts a fresh process for each
`alunan check --locked --bin server`. Each cold check has a new home
directory. The unchanged and edited checks keep that home. The system
file cache stays warm. Wall time includes process startup and exit.
The driver also records user plus system CPU time and peak resident
memory for each child.

In [line](../../examples/websocket/src/handshake.alu), changing
`n < 2` to `n <= 1` preserves the guard before `into[n - 2]`.
Changing it to `n < 1` allows subtraction at one. With cached successes
present, the checker must exit 2 and report the unsafe subtraction.
Restoring `n <= 1` must succeed. The driver compares status and both
output streams against fresh checks of the invalid and repaired files.
These replays and the separate `--trace` run stay outside the timings.

The input tree was `3f3b083f61a09db684ed4d35c6de72b5d8f75954`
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

## Repeat the profile

Use Python 3.11 or later on macOS or Linux. Run the driver from this
revision against a release compiler built at the baseline commit.
The following commands keep the baseline sources and outputs separate.

```sh
set -eu
mkdir -p target
base=$(mktemp -d "$PWD/target/check-base.XXXXXXXX")
git archive 5d945f516052950bbe3ada1a481089aa5456e2cb > "$base/source.tar"
tar -xf "$base/source.tar" -C "$base"
cargo build --manifest-path "$base/Cargo.toml" --target-dir "$base/target" --release --locked --offline -j1 --bin alunan
before="$base/target/release/alunan"
python3 -B scripts/check-cost/measure.py --trace "$before" > "$base/trace.jsonl"
python3 -B scripts/check-cost/measure.py "$before" > "$base/baseline.jsonl"
```
