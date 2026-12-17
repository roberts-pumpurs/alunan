# 0901. Reuse an unchanged Darwin executable

## Question

If I change the WebSocket server's HTTP rejection message and rebuild,
can a client still receive the old message?

```sh
rg -n 'fn main|parallel\(worker\)|serve\(connection\)|acceptUpgrade|Bad Request' examples/websocket/src/{bin/server,handshake}.alu
rg -n 'compile_observed|plan.execute|unit.link|native::emit|distribution::build|linked::verify|fs::rename' src/adr_0058_tooling_defaults.rs
rg -n 'for_build|identity|restore|publish|reuse native' src/adr_0040_compiler_distribution{.rs,/cache.rs}
```

Follow `main` through `worker` and `connection` to `acceptUpgrade`.
The response bytes appear in the generated C. Changing those bytes
rules out the old executable. A rejected edit leaves the previous
installation in place. Check the build status before starting it.

## Decision

[The phase measurements](0800-application-build-phases.md) showed that
an unchanged build still compiled and linked the whole C file. Reuse
the linked image after C emission. Every invocation still resolves the
package, checks the lock and program, and runs the required proof plan.
The compiler checks the staged image's imports against the current
program before it installs any selected binary.

The [driver](../../src/adr_0040_compiler_distribution.rs) stages a new
file on every build. It never trusts the installed output. Deleting,
replacing or removing execute permission from that file cannot change
the next build. The current umask applies when the compiler restores
an image. The staged name matters because Apple ld uses it as the
code signature identifier. A different `-o` destination leaves that
name alone.

The [cache](../../src/adr_0040_compiler_distribution/cache.rs) keys each
image by the canonical source path, Alunan checker identity, target,
staged name, exact C and Clang command. It hashes Clang, ld, the Xcode
version and resource seal, SDK settings and macOS version on each lookup.
This assumes an intact Xcode installation. The compiler does not verify
each system header against the seal. To trace a hit, follow `identity`
and `restore`, or run `alunan build --locked --bin server --trace` in
`examples/websocket` and look for `reuse native executable`.

Reuse requires arm64 macOS, the system `xcrun` and the default toolchain
and SDK in `/Applications/Xcode.app`. The driver disables default Clang
configuration files and uses a fixed search path. It forwards the two
process reporting variables used below. Custom include paths, deployment
targets, alternate tools and Rust archives take the ordinary build path.
Compiler diagnostics prevent publication, so the next build repeats
the diagnostic. Other targets keep their existing drivers.

After import verification the compiler atomically saves the version
string and executable in `~/Library/Caches/alunan/native-v1`. A keyed
BLAKE3 tag binds both to the build inputs. The private key lives beside
the directory in `native-key-v1`. This trusts the user's home and key.
Anyone who can replace both the key and the entry can forge a result.
Neither file belongs in the checkout. The compiler rejects redirected
or shared entries, incomplete data and images whose entry exceeds
64 MiB. A failed cache write leaves the build usable. Delete the
directory to discard the images.

## Checks

On arm64 macOS with Xcode and Zig in `PATH`, run the
[Darwin build test](../../tests/darwin-build.py) against a release compiler.

```sh
python3 -B tests/darwin-build.py target/release/alunan
python3 -B tests/native-imports.py target/release/alunan
cargo test --locked --release --test incremental
```

The first test sets `CC_PRINT_PROC_STAT` and `CC_PRINT_PROC_STAT_FILE`
for Apple Clang. A clean build must report one `clang` job and one
`ld` job. An unchanged build and a build after deleting the executable
must report neither. The test runs the result after each build.
It also replaces the output with an older program, changes an imported
function, breaks and repairs its type, and switches targets. A stale
lock must stop the build before Clang starts.

The [import test](../../tests/native-imports.py) substitutes an executable
with extra imports. The compiler must reject it and leave both installed
binaries intact. The [proof test](../../tests/verification.py) changes a
server claim after building the client. An open claim must block the
next client build and run.

## WebSocket server measurement

The median unchanged build fell from 668 ms to 176 ms. The proposed
[50 ms budget](../post-wave-6.md#build-measurements) remains open.

```sh
python3 -B tests/darwin-build.py --compare "$BASE_RELEASE" "$CANDIDATE_RELEASE"
```

Build both compilers with `cargo build --locked --offline --release -j 1`.
Use base `190c12071b3458d2682846592020a9ac6922f2f4` and candidate
`69b1bd754d1016bd65822646537d4a7409b8a10d`. Both used the same
WebSocket package, Git tree `3f3b083f61a09db684ed4d35c6de72b5d8f75954`.
Each side started with its own empty home and no executable.
The system file cache stayed warm. The package requests no Lean jobs.
Both compilers checked the lock and program on every build.

The test times a new `alunan build --locked --bin server` process
through exit and output capture. It alternates base then candidate.
The first pair primes the caches. Outside the timer, the test sends
an incomplete upgrade request over loopback. All 12 builds and exact
HTTP replies passed. The table gives milliseconds rounded to one
decimal. With five trials the nearest-rank p95 is the maximum.

| Compiler | Prime | Trial 1 | Trial 2 | Trial 3 | Trial 4 | Trial 5 | Median | p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Base | 3545.7 | 590.7 | 597.4 | 667.6 | 941.2 | 727.0 | 667.6 | 941.2 |
| Candidate | 3567.8 | 122.2 | 133.4 | 197.4 | 339.2 | 175.9 | 175.9 | 339.2 |

The Apple M5 Max had 18 logical CPUs and 48 GiB of memory. Other
builds ran concurrently. One-minute load averages ranged from 33.2
to 33.9 during the timed trials. The host ran macOS 27.0.1 build
26A434, Xcode 27.2 build 27B52, SDK 27.2, Apple Clang 21.0.0 with
`-std=c11 -O2`, and ld 27106.1. Both release builds used Rust and
Cargo 1.99.1 and the [same Z3 archive as the baseline](0800-application-build-phases.md#measurement-environment).

In a separate unchanged server trace, Clang and ld used 543 ms of
CPU time on the base. Neither ran on the candidate. Peak resident
memory reported by `wait4` fell from 63.3 MiB to 22.8 MiB in that
pair. Changing `Bad Request` to `Invalid Upgrade` ran both jobs once.
Repeating that build ran neither. Both replies contained the new text.

To locate the remaining cost, a separate package built 12 binaries
with one integer return each. All 12 reported reuse under `--trace`.
The macOS `sample` tool found 384 of 700 main thread samples in SHA-256
and 116 in file reads under `identity`. A future experiment could
measure the cost of identifying the installed tools once per command.

## Combined build check

After moving Base64 into its own package, the [phase driver](../../scripts/build-phases/measure.py)
recorded [one run per state and program](../../scripts/build-phases/reuse.jsonl).
All four unchanged programs reused their executable and checked its imports.
All four clean builds and all four source edits ran the compiler and linker.
The unchanged server took 191 ms, including 90 ms in the native driver.
The 50 ms target remains open.
