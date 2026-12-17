# Call a Rust checksum from Alunan

The first two commands call [the same Rust function](checksums/src/lib.rs).
It adds the bytes modulo 2^32. The bytes 1, 0, 255 give 256 and an
empty slice gives 0. Both commands exit with status 0 on success.

The [foreign command](src/main.alu) declares
`Foreign<rust::checksums>, Abort, Stall` on the helper and on `main`.
After the last use of a shared slice it changes the first byte and
checks that the new sum is 257. Moving the write above the call
violates the loan.

The [reviewed command](src/bin/reviewed.alu) forbids allocation,
waiting, suspension, nontermination, panic, abort and raising an error.
The compiler checks the [admission record](../../src/adr_0091_cargo_integration/bridge/admission.rs)
before accepting those promises. The `window` helper checks both
endpoints before passing the selected bytes to `checksum`. An empty
range makes one call. An invalid range returns zero without calling
Rust.

## Run both commands

Use rustup with stable Rust and the pinned nightly. On arm64 macOS,
install the Command Line Tools. Linux builds require Zig and the
nightly Rust target for the selected architecture. From the repository
root run

```sh
rustup toolchain install nightly-2026-11-25 --profile minimal
cargo build --locked
cd examples/rust-checksum
alu=../../target/debug/alunan
"$alu" check --locked
"$alu" explain --host --locked --bin reviewed
"$alu" build --locked
"$alu" run --locked --bin rust-checksum
"$alu" run --locked --bin reviewed
```

Search the host report for `Generated Rust sources`. In that directory,
`alunan_adapter_0/lib.rs` contains the typed call and `lib.rs` converts
the pointer and length into a slice. Cargo compiles a private copy.
Editing an inspection copy cannot change the executable.

## Stop a Rust scan from Alunan

The third command passes Alunan callbacks to two [reviewed Rust
visitors](../../docs/adr/0134-rust-visitors.md). Run it in the same
directory after building the package.

```sh
"$alu" explain --host --locked --bin visitor
"$alu" run --locked --bin visitor
```

In the [visitor command](src/bin/visitor.alu), `Count` borrows a
`Scan` record. The callback stops after byte 2. On input 1, 2, 3 the
sum is 3 and the record counts two visits. The caller then resets
the record and uses it again.

The fallible callback rejects bytes above 127. For `A` followed by
255 and `B`, Rust stops on 255 and returns that error code. If byte
2 precedes 255, the callback stops normally before it sees the error.
The program exits with status 0 after checking both cases.

## What the review covers

The compiler admits the public re-export `byte_sum::digest` of
`sum::hash` and the functions `visit` and `try_visit` in the local
package `byte-sum` version 0.1.0.
The [manifest](alunan.toml) enables only `digest` and leaves defaults
off. The crate has no dependencies or build script. The review applies
to the optimized core bridge with panic set to abort on arm64 macOS,
arm64 Linux and x86-64 Linux. The compiler checks the rustc commit.
It hashes the crate manifest, library source, bridge generator, build
checks, allocator source, both Alunan visitor declarations, Cargo
metadata reader, workspace generator, signature mapping and rustdoc
reader in that order. The record pins the BLAKE3 hash of the eleven
binary hashes. The bridge uses ThinLTO.
An independent [allocating dependency](../../docs/adr/0130-rust-system-allocator.md)
can share the adapter. The reviewed checksum still requires a core
ceiling and never calls the allocator.

The checksum call lends one shared slice for its duration. A nonempty Alunan
slice lies within a live allocation on these targets and its byte
length fits in `isize`. The bridge checks the length and passes the
original address. For zero length it uses Rust's empty slice. The
function visits each byte once, widens it to u32 and uses wrapping
addition. It retains no reference, allocates nothing and calls no host
service. Neither indexing nor addition can panic in this loop.

This is a source review. It relies on the selected compiler, core
library and native ABI. Changing the implementation while keeping the
signature and lockfile makes the reviewed command fail admission.
The foreign command still requires all three effects. Run
`cargo test --locked --test packages rust::` at the repository root
to exercise these cases.

## Check the proof

On arm64 macOS, inspect the assumed call from this directory.

```sh
../../target/debug/alunan dump-lean --locked --bin reviewed \
    --item checksum --assume rust::checksums::digest
```

[The proof](../../docs/adr/0183-rust-checksum-proof.md) connects this
graph to the Rust body, adapter and slice reconstruction. The
[allocation model](../../docs/adr/0187-checksum-loan.md) checks the
range and token for a live block. Relating that token to a native
address remains a premise. The [window proof](../../docs/adr/0194-checksum-window.md)
follows both guards and the selected subrange. The checker changes
the slice start to zero and requires the event proof to fail. It also
rebuilds each Rust mutation.

The [reuse proof](../../docs/adr/0204-checksum-reuse.md) checks two
calls on the same local array. Swapping the bytes preserves the sum.
The second event must still show the new order. The proof gives the
second loan a fresh identity. The checker rejects a bridge that saves
the pointer in a static. The [loan check](../../docs/adr/0263-checksum-pointer-uses.md)
also follows the pointer through the extracted Rust bodies before
Aeneas translates them. Passing it to an empty helper fails this check
even if the checksum stays the same. A dangling native pointer can
still go undetected at runtime.

The [ordered call proof](../../docs/adr/0211-checksum-answers.md)
checks `incrementSum` for every first byte. Changing the second byte
from 0 to 1 increases the result by one. The reviewed command checks
that the sum increases when the first byte is 255. The proof ties the
two results, 255 and 256 in this case, to the same translated Rust entry.

The [native caller check](../../docs/adr/0220-native-checksum-caller.md)
follows the two-byte stack allocation in the optimized command for
`incrementSum(255u8)`. It checks that both calls use the same live
array and that the comparison uses both Rust answers. A different
allocation with identical bytes still passes the command but fails
the proof.

The [all-byte probe](../../docs/adr/0236-checksum-byte-arguments.md)
takes the address of the same generated function so Clang keeps its
byte parameter. The runner links that body with the Rust archive and
checks all 256 inputs. Storing 255 in place of the argument still
returns true every time. Lean rejects the changed store.

Use Python 3.11 or later, rustup, Lean 4.36.0, Nix with flakes and
Apple Clang 21.0.0, build `clang-2100.4.1.1`. Check the selected build
with `xcrun clang --version`. From the repository root, prepare the pinned
tools outside the checkout. The Nix override skips the extra Charon
symlink. Cargo builds that tool against Alunan's Rust nightly below.

```sh
cargo build --locked
tools=$(mktemp -d)
export AENEAS_DIR="$tools/aeneas" CHARON_DIR="$tools/charon"
export AENEAS_BIN="$tools/pinned/bin/aeneas"
git clone https://github.com/AeneasVerif/aeneas.git "$AENEAS_DIR"
git -C "$AENEAS_DIR" checkout --detach ab0f2177190919e93e9ad19ede397c239ab229eb
git clone https://github.com/AeneasVerif/charon.git "$CHARON_DIR"
git -C "$CHARON_DIR" checkout --detach bea3fcc27f625ee05ffe2a1acd1d761e8d2f32b9
git -C "$CHARON_DIR" submodule update --init --recursive
(cd "$CHARON_DIR/charon" && cargo build --locked --release -p charon)
(cd "$AENEAS_DIR" && nix build --impure --expr \
    '(builtins.getFlake ("git+file://" + (toString ./.) + "?shallow=1")).packages.aarch64-darwin.aeneas.overrideAttrs (old: { postInstall = ""; })' \
    -o ../pinned)
(cd "$AENEAS_DIR/backends/lean" && export CI=1 && lake exe cache get && lake build Aeneas)
python3 -Bu tests/rust-proof.py
```
