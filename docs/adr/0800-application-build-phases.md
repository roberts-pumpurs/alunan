# 0800. Measure application builds by phase

## Question

When a developer edits the WebSocket server, does a warm build skip
checking, C compilation or linking?

```sh
rg -n 'fn main|parallel\(worker\)|serve\(connection\)|acceptUpgrade|Bad Request' examples/websocket/src/{bin/server,handshake}.alu
rg -n 'load_root|compile_observed|plan.execute|native::emit|distribution::build' src/adr_0058_tooling_defaults.rs
rg -n 'for_source|proofs-v1' src/adr_0038_cache_lifetime.rs
rg -n 'reuse arithmetic|rerun arithmetic' src/adr_0061_constraint_checking.rs
```

Follow `main` through `worker` to `connection`. The edit changes the
HTTP response in `acceptUpgrade`. Every build checks the selected
root and emits C for it. The
[cache](0038-cache-lifetime.md) stores proof receipts and evaluated
scalars. A receipt can spare a solver call. It cannot supply an object
file. In the package, run `alunan check --locked --bin server --trace`
to see which arithmetic proofs the compiler reused.

## Decision

Measure the locked packages in a private copy of the commit. Keep
the timers out of the shipped compiler. This leaves the command line
and cache format alone. It costs a separate release build and requires
the reader to follow the probes alongside the source. The build script
hashes compiler sources, so the instrumented compiler has its own
checker identity.

The package manifests request no Lean jobs. The WebSocket
[verification test](../../tests/verification.py) adds the version claim
to its own copy. These builds leave that claim disabled. They still
check the lock and validate the linked executable's imports.

## Results

These samples predate [executable reuse](0901-unchanged-native-builds.md).
The current probes distinguish a restored image from an invocation
of Clang and ld. Both paths still check linked imports.

Checking took 73.7% to 94.5% of wall time across the eight clean builds.
With a warm cache, the native driver took the largest share in every
sample. It accounted for 88.4% to 94.5% on unchanged builds and 75.7%
to 94.6% after the edits. All 24 builds compiled and linked a full C
unit. The [separate trace](#check-cache-reuse) shows which arithmetic
proofs the compiler reused.

The [24 raw samples](../../scripts/build-phases/samples.jsonl) contain
two passes in the order below. Each range gives the smaller and larger
observation in milliseconds. Wall time includes the native driver.
The last two columns report CPU time within that driver.

| Binary | State | Wall | Checking | Native driver | C compile CPU | Link CPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `recursive` | clean | 3473 to 3998 | 2708 to 3075 | 736 to 759 | 381 to 427 | 45.58 to 48.36 |
| `recursive` | unchanged | 575 to 716 | 38.41 to 47.77 | 508 to 642 | 388 to 420 | 40.88 to 43.27 |
| `recursive` | edit | 627 to 639 | 75 to 114 | 474 to 539 | 395 to 418 | 43.84 to 45.57 |
| `tasks` | clean | 9663 to 10985 | 8991 to 10376 | 520 to 610 | 283 to 301 | 48.98 to 54.30 |
| `tasks` | unchanged | 402 to 408 | 8.32 to 9.18 | 360 to 361 | 277 to 288 | 43.59 to 45.02 |
| `tasks` | edit | 406 to 407 | 7.80 to 10.37 | 356 to 365 | 281 to 288 | 39.55 to 41.13 |
| `client` | clean | 6069 to 6811 | 5103 to 5860 | 909 to 910 | 507 to 510 | 48.11 to 49.98 |
| `client` | unchanged | 716 to 765 | 5.12 to 6.37 | 677 to 704 | 480 to 502 | 44.93 to 46.69 |
| `client` | edit | 579 to 641 | 5.13 to 5.70 | 548 to 605 | 469 to 499 | 45.50 to 47.49 |
| `server` | clean | 3685 to 4027 | 2788 to 2966 | 840 to 1007 | 480 to 480 | 39.80 to 47.55 |
| `server` | unchanged | 639 to 769 | 5.76 to 8.14 | 592 to 699 | 465 to 478 | 42.06 to 47.35 |
| `server` | edit | 592 to 737 | 17.03 to 25.12 | 552 to 680 | 474 to 489 | 41.81 to 47.86 |

The next table gives elapsed milliseconds. Resolution sums package,
module and declaration resolution within each build. The raw rows
keep them separate.

| Binary | State | Parse | Resolution | Specialization | Lowering | Emit C |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `recursive` | clean | 3.97 to 11.00 | 6.17 to 14.07 | 0.11 to 0.37 | 1.15 to 2.80 | 1.30 to 2.13 |
| `recursive` | unchanged | 4.42 to 5.09 | 6.13 to 6.30 | 0.12 to 0.16 | 0.99 to 1.40 | 1.23 to 1.35 |
| `recursive` | edit | 4.21 to 4.64 | 5.44 to 7.03 | 0.11 to 0.15 | 1.22 to 1.28 | 1.33 to 1.37 |
| `tasks` | clean | 11.25 to 11.67 | 10.40 to 13.15 | 0.30 to 0.31 | 3.85 to 4.28 | 1.24 to 1.33 |
| `tasks` | unchanged | 8.38 to 8.86 | 9.21 to 9.28 | 0.24 to 0.25 | 2.28 to 2.30 | 1.10 to 1.14 |
| `tasks` | edit | 7.62 to 11.44 | 8.51 to 9.33 | 0.25 to 0.26 | 2.19 to 2.56 | 1.17 to 1.40 |
| `client` | clean | 5.96 to 7.03 | 4.02 to 6.76 | 0.20 to 0.38 | 2.39 to 2.52 | 3.31 to 3.83 |
| `client` | unchanged | 6.25 to 8.12 | 4.45 to 7.93 | 0.21 to 0.22 | 1.44 to 1.79 | 3.08 to 4.54 |
| `client` | edit | 5.70 to 6.67 | 4.39 to 5.38 | 0.22 to 0.77 | 1.49 to 1.94 | 2.62 to 2.85 |
| `server` | clean | 5.09 to 7.08 | 3.97 to 8.49 | 0.17 to 0.18 | 1.67 to 1.78 | 1.88 to 1.95 |
| `server` | unchanged | 5.81 to 6.70 | 5.08 to 5.39 | 0.16 to 0.43 | 1.50 to 4.83 | 1.99 to 2.64 |
| `server` | edit | 5.52 to 5.72 | 4.37 to 4.91 | 0.15 to 0.17 | 1.31 to 1.37 | 1.93 to 1.99 |

Both passes used the same optimized compiler. All 40 successful
builds produced the expected program behavior. All 16 deliberately
invalid builds returned 2 with the expected type error. Warm and
clean diagnostics matched byte for byte.

## Measurement environment

The compiler and applications came from
`3c9587e2a2913c42809368acaece0ee8e9b804f3`. The scripts and private
patch came from `6704223d833240132f843319cf6d390ac2eb7121`.
The host was an Apple M5 Max with 18 logical CPUs and 48 GiB of RAM
on macOS 27.0.1 build 26A434. The native target was `aarch64-apple-darwin`.

- Rust 1.99.1 `58cf8f9c3`, LLVM 23.1.1 and Cargo 1.99.1 `5f94df478`.
- Xcode 27.2 build 27B52, SDK 27.2, Apple Clang 21.0.0
  `clang-2100.4.1.1` with `-std=c11 -O2` and Apple ld 27106.1.
- Python 3.14.7. A temporary Cargo link override reused the local
  Z3 5.4.1 static archive for `z3-sys` 0.14.2. Its SHA-256 was
  `064ea43239503462bbae2f266be163f16c1bef2d85595eb19457d598200dc3f7`.

Other Rust builds and Lean jobs ran concurrently. The one-minute
load average was 27.45 between passes, reached 56.82 during the
second pass and ended at 39.97. Two samples per state in fixed order
cannot establish a speed difference between unchanged and edited
builds or predict performance on an idle machine.

## Repeat the measurement

Use arm64 macOS with Xcode, Python 3.11 or later and the locked Cargo
sources available offline. Run these commands at the repository root.

```sh
python3 -B scripts/build-phases/test_measure.py
sh scripts/build-phases/run.sh > samples.jsonl
```

The [wrapper](../../scripts/build-phases/run.sh) archives `HEAD`, applies
the [timers](../../scripts/build-phases/probes.patch) and builds
`alunan` with Cargo's release profile and one job. Local edits stay
out of the snapshot. The wrapper removes the snapshot on exit. To
keep the compiler for a second pass, set `CARGO_TARGET_DIR` to an
absolute private directory before running the wrapper. Then run
`python3 -B scripts/build-phases/measure.py "$CARGO_TARGET_DIR/release/alunan"`
at the same revision.

The [driver](../../scripts/build-phases/measure.py) copies the sources,
manifests and locks for each binary into a separate directory. It runs
`alunan build --locked --bin NAME -o PATH` three times at the same
source path. The first build starts with an empty home. The second uses
the populated proof cache without a source change. The third keeps the
cache and edits one file. System file caches can stay warm throughout.

| Binary | Edit | Observable result |
| --- | --- | --- |
| `recursive` | Change the reported path prefix. | The matching line starts with `root/file` instead of `./file`. |
| `tasks` | Write the task name without a line ending. | The plan prints five bytes for `check` instead of six. |
| `client` | Rename the command in the usage string. | With no arguments the client exits 2 and prints `Usage: ws-client` on stderr. |
| `server` | Change the rejection text in `handshake.alu`. | A loopback peer sends an incomplete upgrade request and reads `400 Invalid Upgrade`. |

For each successful build the driver runs the executable and checks the
status and exact bytes, including the server reply. It compares compiler
status, stdout and stderr across matching builds. In a separate check
it appends an `Int` function that returns `false`, requires the type
error and restores the original file. The repaired build must match
the first build. It deletes the private home and binary before each
clean replay of the bad edit and the valid edit. A difference fails
the run. These checks cover the inputs above. They do not compare
executable file bytes or exercise a successful WebSocket exchange.

## Read the timers

```sh
rg -n 'recover_at|lower_declarations|instances::resolve|lower_all|generic_call' src/adr_0062_parser_architecture src/adr_0036_compiler_architecture
rg -n 'phase::start|COMPLETED|proc-stat-report' scripts/build-phases/probes.patch
```

Each JSON line records one process. `wall_ns` starts before launch
and ends after exit and output capture. It excludes Cargo, fixture
setup, edits, executable checks and the four extra builds per binary.
The driver sums repeated spans of the same name in `phases_ns`.

| Elapsed time | Work inside the timer |
| --- | --- |
| `package_discovery`, `package_resolution` | Select the package and binary, then resolve dependencies and check the lock. |
| `module_resolution` | Read files, resolve imports and assemble the root, excluding parser calls. |
| `parse` | Lex and parse in `recover_at`, including calls for name classification. |
| `resolution` | Resolve declarations and signatures in `resolve::resolve`. |
| `specialization` | Resolve initial instances, prepare generic signatures, select concrete calls and queue pending or inferred variants. |
| `lowering` | Build graphs and infer types, excluding the timed specialization work. |
| `checking` | Run post-lowering checks, including loan analysis, solver calls, cache access, erasure and compile-time evaluation. |
| `verification_plan`, `verification` | Plan and execute required package verification, including the empty job check. |
| `emit_c` | Generate C. |
| `native_driver` | Locate the tools and SDK, check cache eligibility and either restore an image or compile and link C. |
| `linked_verify` | Check the linked image against the target and host grants. |

Each timer subtracts completed child spans on its thread. A generic
call still infers argument types during lowering. The specialization
timer covers the selection that follows inference. Reading only
`specialization` understates the cost of compiling generic code.
Startup, publishing the executable and some probe overhead fall outside
the elapsed phases.

On a cache hit, `native_reuse` is a zero-valued marker. The driver
requires the two CPU fields to be absent on that path. On a miss it
requires both. Every sample includes `native_driver` and `linked_verify`.

The two `_cpu` fields overlap `native_driver`. Apple Clang reports
total CPU microseconds for `clang` and `ld` through
`-fproc-stat-report` in the same invocation. The probes convert these
values to nanoseconds. Keep them separate from all elapsed times.
The driver reports no separate elapsed time for compilation and linking.

## Check cache reuse

A separate run of the unmodified release compiler used
`alunan check --locked --bin NAME --trace` in each private package.
Repeat the clean, unchanged and edited sequence above. Count
`reuse arithmetic(` and `rerun arithmetic(` in stderr. These counts
exclude borrow proofs and evaluated scalars.

| Binary | Clean reuse / rerun | Unchanged reuse / rerun | Edit reuse / rerun |
| --- | ---: | ---: | ---: |
| `recursive` | 1 / 51 | 51 / 1 | 50 / 2 |
| `tasks` | 0 / 111 | 111 / 0 | 111 / 0 |
| `client` | 0 / 67 | 67 / 0 | 67 / 0 |
| `server` | 0 / 62 | 62 / 0 | 61 / 1 |

An empty cache can yield a hit within one process. The first search
check proved `selectPaths` and then reused its receipt. The unchanged
check reran `Pieces.next`. The search edit also reran `main`.
The server edit reran only `acceptUpgrade`. Both `tasks` and the client
changed observable output while reusing every arithmetic receipt.
