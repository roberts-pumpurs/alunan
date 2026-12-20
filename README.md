<img src="assets/icon.svg" width="64" height="64" alt="">

# Alunan

Alunan is an experimental programming language. The compiler checks
ownership, bounds and declared effects before building a native program.
On Apple silicon, it lowers checked code through MLIR and LLVM.

[Language reference](docs/reference/README.md) · [Examples](examples/) · [Contributing](CONTRIBUTING.md) · [Roadmap](docs/roadmap.md)

## Try Alunan

The first binary release targets Apple silicon on macOS 27 or later.
Install Apple's Command Line Tools with `xcode-select --install`.
The [installer](https://roberts-pumpurs.github.io/alunan/) downloads
the latest [release](https://github.com/roberts-pumpurs/alunan/releases).
If there is no macOS archive yet, [build from source](CONTRIBUTING.md#build-and-test).

```sh
curl -fsSL https://roberts-pumpurs.github.io/alunan/install.sh | sh
export PATH="$HOME/.local/bin:$PATH"
```

The [installer](scripts/install.sh) checks the archive checksum and
installs under your home directory. See [install and rollback](scripts/install.md)
for offline installation and version selection.

Save this program as `hello.alu`.

```alunan
use std::io::*;

fn main() -> Int needs Stdout {
    match Stdout.line(b"Hello, Alunan!") {
        Ok(_) => 0,
        Err(_) => 1,
    }
}
```

```sh
alunan check hello.alu
alunan build hello.alu -o hello
./hello
```

This prints `Hello, Alunan!`. Remove `needs Stdout` and run
`alunan check hello.alu` again. The compiler points to the missing
effect before any code runs.

## Build a package

The [WebSocket project](examples/websocket/README.md) contains a shared
Alunan library, a client and a server. Run `alunan check --workspace`
at a workspace root, `alunan build --locked` in a package, or
`alunan explain --host --bin server` to trace the required services.
Use `alunan targets` to see the native default, build tools and runners.
The command checks which executables are on `PATH` without starting them.
Native builds check the SDK and invoke the linker. Programs with
[Rust imports](examples/rust-checksum/README.md) also need rustup,
stable Rust and `nightly-2026-11-25` during source checking.
Install both toolchains to run the full compiler test suite.
The [hex decoder](examples/rust-hex/README.md) shows how Alunan
handles a Rust error after a partial write. The
[median example](examples/rust-median/README.md) selects the system
allocator for a Rust vector. The [word counter](examples/rust-std/README.md)
opts into native Rust std. The [owner example](examples/rust-owner/README.md)
borrows a Rust checksum across calls and checks its destructor count.
The [visitor command](examples/rust-checksum/README.md#stop-a-rust-scan-from-alunan)
passes a callback to Rust and stops a scan on an error.
Programs start with core. Import allocation and host operations
explicitly. A host operation also requires a declared effect and the
corresponding binding or launch grant.

The [weather workspace](examples/weather/README.md) shares a driver
between a core-only simulator and ARM firmware for a virtual device.
See [implementation status](docs/language-completeness.md#current-implementation)
for the supported library and target subsets.

## Check for likely mistakes

Run `alunan lint examples/grep.alu` on a file or `alunan lint --workspace --locked`
in a workspace. The command runs the same checks and required proofs
as `alunan check`. It then checks for four [common mistakes](docs/adr/0231-default-lints.md#prototype)
and prints warnings to stderr. Warnings leave the exit status at 0.
The linter never rewrites source.

For example, `end = end;` leaves the cursor unchanged and
`end != end` hides the failed update. The [header example](docs/research/clippy-and-dylint.md#a-passing-program-can-hide-two-mistakes)
exits successfully with both mistakes. The linter points to both
operands of each mistake. It also checks for adjacent literal writes to
one byte and redundant `discard` on a `Unit` expression.

To change a rule, put `lints/policy.toml` beside the workspace lock.
This example makes a self-comparison fail the lint job.

```toml
version = 1

[levels]
"alunan/self_comparison" = "deny"
```

Choose `off`, `warn` or `deny` for each built-in. A denial gives
`alunan lint` exit status 1. An invalid policy gives it status 2.
The [WebSocket example](docs/adr/0231-default-lints.md#prototype) shows
how to enable `alunan/discarded_result` and explain one exception.
`check`, `build` and `run` ignore lint levels and exceptions.

A workspace can also [check discarded results with a project rule](docs/adr/0246-project-lint-rules.md).
Run `alunan lint inspect` to see the module hashes without executing any
rule. Read the policy and WebAssembly text before setting
`ALUNAN_LINT_TRUST` outside the checkout. The rule receives facts about
each discard, including whether the call wrote to standard error.

## Read compiler errors from an editor

Run `alunan check --json FILE.alu` for a standalone source or
`alunan check --json --locked` in a package. Each diagnostic includes
a path, a message and a byte range in the saved UTF-8 source. The end
offset is exclusive. Related locations can point to other files.

Check the exit status even when the diagnostics array is empty. A
required proof can fail with status 1 and details on stderr. Status 2
means the command could not complete. See the [version 1 report](docs/adr/0700-check-diagnostics.md)
for the schema and an example.

## See which calls can suspend

With Vim 9.1 and `+textprop`, open a standalone file from the checkout.

```sh
cargo build --locked
PATH="$PWD/target/debug:$PATH" vim -S editors/vim/alunan.vim tests/programs/lending-cursor.alu
```

Run `:AlunanSuspension`. Vim underlines `pause()` because its signature
declares `Suspend`. Editing clears the marks and saving refreshes them.
Run the command again when an imported file changes. The [compiler report](docs/adr/0284-suspension-sites.md)
also accounts for the callback or handler bound at each call.

## Package the compiler for arm64 macOS

Contributors can build a local archive with the [recorded tool versions](scripts/macos-toolchain.txt),
CMake, Python 3 and the Rust documentation component.

```sh
nix develop .#release -c scripts/build-macos.sh
cd target
shasum -a 256 -c alunan-arm64-macos.tar.gz.sha256
tar -xzf alunan-arm64-macos.tar.gz
cd alunan-arm64-macos
bin/alunan check examples/grep.alu
printf 'bark\noak\n' | bin/alunan run examples/grep.alu ark
```

The [packager](scripts/package-macos.py) tests the extracted archive before
publishing it under `target/`. The compiler includes Z3 and the current
built-in library. The [installed commands](scripts/installed.md) need
Apple's tools only for native builds. This local archive has no Developer
ID signature or notarization. See the [release checklist](scripts/release.md)
for staging and verifying a draft.

## Run the grep matcher

Install stable Rust, CMake, Python 3 and a C++ toolchain. Cargo builds
the bundled Z3 solver on the first build. If CMake is missing and you
have uv, prefix Cargo commands with `uv run --no-project --with cmake`.

```sh
cargo build --locked
target/debug/alunan check examples/grep.alu
printf 'bark\nark ark\noak\n' | target/debug/alunan run examples/grep.alu ark
```

The command prints `bark` and `ark ark` on separate lines.
[Alunan reads chunks and assembles lines](examples/grep.alu). A match
can span reads. When a complete line and its newline fit in one read,
the matcher borrows the bytes directly. It saves partial lines in a
[growable buffer](docs/adr/0004-allocation.md#runnable-prototype).

```alunan
let mut pending: Buffer<A> = Buffer.empty();
defer Buffer.free(move pending, alloc);
```

Search for `appendGrowing` to find where grep can request storage.
The buffer keeps its capacity between lines. If growth fails, grep
releases the buffer, reports `grep: out of memory` and exits with status 2.

## Trace cleanup through a failed write

```sh
target/debug/alunan dump-ir examples/grep.alu > target/grep.ir
rg -n 'fn search|call report|try |Buffer.free' target/grep.ir
```

Each root starts with the dump format version, compilation target and
word width. Find `call report` inside `search`. The next instruction names the
success and error blocks. Follow the `err` block to `Buffer.free`.
The release points to the deferred call and the return points to
the `?` that propagated the error. Locations use `@line:column`,
starting at one. Block and value numbers are local to each function.
A `p` names a provider parameter and an `h` names a handler installed
in that function. The dump runs the same checks as `run`.

For a pure function, `target/debug/alunan dump-lean examples/line.alu --item matches`
prints the checked graph for Lean. See [the supported operations and
WebSocket proof](docs/adr/0135-checked-lean-export.md).
The [report proof](docs/adr/0136-lean-requests.md) traces the output
request and checks that a broken pipe reaches the caller.
The [matcher proof](docs/adr/0137-matcher-totality.md) covers every
representable line and pattern, including empty inputs.

## Build a native command

On arm64 macOS, install Apple's Command Line Tools with
`xcode-select --install` if needed. Build and run the same source.

```sh
target/debug/alunan build examples/grep.alu -o target/alu-grep --trace
printf 'bark\noak\n' | target/alu-grep ark
target/debug/alunan dump-c examples/grep.alu > target/alu-grep.c
```

The executable prints `bark` and exits with status 0. The trace shows proof times and build tools. Use `target/debug/alunan check examples/grep.alu --trace`
to see proof timings and definition addresses without invoking Clang.
Search the C dump for `// search at line` and
`release(` to follow the checked cleanup paths.

Every executable declares one [root main](docs/adr/0072-program-entry-points.md).
The launcher calls it once with the inputs it requests.
[Stream](examples/stream.alu) runs its own read loop.
[Line](examples/line.alu) and [capture](examples/capture.alu) pass a
callback to [visitLines](src/library/visitLines.alu). All three
commands accept one nonempty pattern without a newline. Each command
checks the pattern and chooses the exit status.

See [the forwarding handler](tests/programs/native-handler.alu) for a
local handler that counts calls and forwards them to an outer handler.

## Compile with LLVM or MLIR

Native builds use the
[Alunan dialect](docs/adr/1308-alunan-mlir.md) on arm64 macOS or for
the Thumb weather board. The binary release includes `alunan-opt` and
LLVM and MLIR 23.1.8. For a checkout on Apple silicon, run the following
commands after installing the [prerequisites](CONTRIBUTING.md#build-and-test).

```sh
nix develop .#release
. ./scripts/llvm-tools.sh
cargo build --locked --release
export ALUNAN="$PWD/target/release/alunan"
"$ALUNAN" dump-mlir examples/grep.alu > target/grep.mlir
"$ALUNAN" build examples/grep.alu -o target/grep-mlir
printf 'bark\noak\n' | "$ALUNAN" run --backend mlir examples/grep.alu -- ark
```

Use [the MLIR instructions](scripts/mlir/README.md#alunan-mlir) to
inspect the optimized module. To compare [direct LLVM generation](docs/adr/1307-llvm-objects.md),
use `dump-llvm` and `--backend llvm`. Both paths generate native objects
without translating applications to C. Cargo builds the macOS runtime
from Rust and C when it builds Alunan. Native links use the macOS SDK
and linker. Rust imports require the package's pinned toolchain.

The macOS archive builds programs only through MLIR. Source builds also
provide C for Linux and WASI and allow explicit C and direct LLVM comparisons. Without an explicit backend, `run` still
uses the interpreter where available. Put program arguments after
`--` to pass a literal `--backend` argument.

## Import a function

The [command](tests/programs/source-import.alu) imports
[output.alu](tests/programs/support/output.alu), which imports
[rules.alu](tests/programs/support/rules.alu). Each file can call
its own functions and the `pub fn` declarations of its direct imports.
The [visibility rules](docs/adr/0007-explicit-effects.md#public-functions-across-files)
apply to callbacks and refinements too.

```sh
target/debug/alunan check tests/programs/source-import.alu
target/debug/alunan run tests/programs/source-import.alu ark
target/debug/alunan build tests/programs/source-import.alu -o target/select
target/select ark
```

Both runs print `ark` and exit with status 0. Pass `bark` to get
status 1 and no output. Use `dump-ir` to see the file and line for
each call.

## Read at an offset

The [checked offsets program](tests/programs/checked-offsets.alu)
uses `checkedAdd(base, offset)?` and `getByte(bytes, i)?`. The first
can return `Overflow`. The second returns `BoundsError` when the sum
fits but lies outside the slice. `wrappingAdd` wraps at the target
word size. It gives no proof that an index fits. These operations
currently use the provisional names in [ADR 0041](docs/adr/0041-indexing-and-arithmetic.md)
and have built-in implementations.

## Recover locally with attempt

In the [nested attempt program](tests/programs/attempt.alu), a failed
lookup exits the inner `attempt` and releases its work buffer. The
outer buffer remains available for printing. Run the program without
arguments to see `outer` and exit status 1. Supply an argument for
status 0. A plain `-> Bool { ... }` checks the value type and leaves
the destination of `?` unchanged. An explicit `return` always leaves
the function.

The [error cleanup program](tests/programs/errdefer.alu) uses
`errdefer` for two owners. The inner failure releases `part`. Only
a failure leaving the function releases `outer` through its
`errdefer`. Both success paths free their own buffers explicitly.

The [two-buffer example](tests/programs/chained-cleanup.alu) compares
local `defer` with passing a release function to a helper. Follow
`using` to see why it saves the work result until both buffers are free.

## Evaluate a matcher at compile time

The [matcher example](tests/programs/comptime.alu) calls the same
function twice. Only the first call uses [`comptime`](docs/adr/0003-compile-time-evaluation.md).

```sh
target/debug/alunan check tests/programs/comptime.alu --trace
target/debug/alunan dump-ir tests/programs/comptime.alu
target/debug/alunan run tests/programs/comptime.alu
```

In `main`, look for `Bool = 1` on line 2 and `call matches` on line 3.
The program prints `match` when both calls return true. Run the check
again to see `reuse comptime(matches)`.

## Inspect proof reuse

Run `target/debug/alunan check examples/grep.alu --trace` twice.
The second trace should report `reuse arithmetic(matches)`. Each
command reads the saved file and checks the current implementation.
The [cache](src/adr_0038_cache_lifetime.rs) saves successful arithmetic
and numeric borrow proofs. Line shifts preserve the proof. A failed
check always uses current spans. Compile-time results have separate
entries keyed by [definition address](docs/adr/0002-definition-identity.md),
literal inputs and evaluation budget.

On macOS the cache lives under `~/Library/Caches/alunan/proofs-v1`.
Deleting that directory forces fresh proofs and evaluations. Keep it private to the
compiler user. The checksum detects damaged entries. Anyone who can
write the cache can also forge a successful result.

## Try a different handler

`report` requires `Output`. The [matcher](examples/line.alu) defines two
handlers for it. In `visit`, change `with Terminal` to `with BrokenPipe`.
Try the per-line example after that edit.

```sh
printf 'bark\n' | target/debug/alunan run examples/line.alu ark
```

The first matching line triggers a write error and exit status 2.
A nonmatching line never requests output.

`BrokenPipe` needs no host services, so you can also remove `needs Stdout`
from `visit` and `Stdout` from the effects of `main`. Switch back to `Terminal` with that permission still absent
and `alunan check` points to the handler that requires it.
See the [effect rules](docs/adr/0001-typed-effects.md) for nested calls.

## Capture output in memory

The [collector](examples/capture.alu) installs a [stateful handler](docs/adr/0063-stateful-handlers.md)
with `Capture(&mut buffer, &mut n)`. After the call, Alunan compares the
captured bytes and newline with the input. The command prints nothing.

```sh
target/debug/alunan check examples/capture.alu
printf 'bark\n' | target/debug/alunan run examples/capture.alu ark
echo $?
```

Expect 0 for a verified match and 1 for a miss. Each input line gets a
fresh 8192-byte buffer. A matching line longer than 8191 bytes leaves
no room for the newline and returns a write error with status 2.

The [full pilot](examples/grep.alu) checks the argument count and pattern,
writes diagnostics to [stderr](docs/adr/0125-standard-error.md) and
returns the exit status. Run `target/debug/alunan explain --host examples/grep.alu`
to trace the standard streams through the handlers. The host passes the source
path as `argv[0]` and preserves the remaining arguments as bytes. The
[stream example](examples/stream.alu) shows how to replace the host
handlers in source.

See the [implementation checklist](docs/implementation.md) for tests and
Rust modules, the [design records](docs/README.md) for decisions and the
[pilot cases](docs/grep.md) for expected behavior.

[Ideas to explore](IDEAS.md)


## License

Use Alunan under either the [MIT license](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your option. Bundled third-party
components retain their own licenses.
