# 1106. Measure package bytes and linked code separately

## Does a lock entry for Base64 put an encoder in the executable?

No. The core program and the same program with a locked, unused Base64
dependency produced identical executables in five clean comparisons.

```sh
rg -n 'base64_codec|fn main|base64\(|equal\(' scripts/package-footprint/{core,base64}
rg -n 'Role.ReadOnly|encode\(|Stdout.line|pub use' tests/conformance/modules/client/{src/main.alu,roles/src/lib.alu}
rg -n 'base64_codec|issue_auth|roles' tests/conformance/modules/client/{alunan.toml,roles/alunan.toml} examples/issue-auth/alunan.toml
rg -n 'fn base64|dest.len|dest\[out' examples/base64/src/lib.alu
rg -n 'fn verify|fn imports|image.imports|Ty::Allocator' src/adr_0071_host_environments/linked.rs
```

The [core program](../../scripts/package-footprint/core/src/main.alu)
compares two arguments. The [runner](../../scripts/package-footprint/run.py)
also builds that source with the Base64 manifest and lock. Follow
`used` in `sample` to see which build selects the
[caller](../../scripts/package-footprint/base64/src/main.alu) that
encodes the first argument before comparing it with the second.

The [installation client](../../tests/conformance/modules/client/src/main.alu) passes
eight bytes of local storage to `encode`. Follow the
[re-export](../../tests/conformance/modules/client/roles/src/lib.alu)
through `base64_codec` to [the loop](../../examples/base64/src/lib.alu).
It writes four bytes per group. The label `read` takes two groups.
The client sends `cmVhZA==` and a newline to stdout.

The lock also lists `issue_auth`. The client uses its `Role` type and
never issues a session. A lock search finds the packages available to
each caller. Follow the calls to see which operations the program needs.
The [compiler](../../src/adr_0071_host_environments/linked.rs) checks
the imports it finds against the permitted names. Read the linked image
to see which names survived optimization.

## Decision

Measure the [local index](1104-local-package-index.md) archive separately
from the source files it contains. Compare three native builds. Use the
same program with and without a locked dependency to isolate the cost of
declaring it. Then call the encoder. Count both the file bytes and the
code bytes in the Mach-O `__TEXT,__text` section. Segment alignment,
data and signatures can change the file size independently of code size.

Check installation with a separate application. The client's stdout
request would change the imports in a core-only comparison.

## Reproduce the checks

Use Python 3.12 or later, Xcode and the arm64 macOS release compiler.
Run in the repository root.

```sh
export ALUNAN=/absolute/path/to/alunan
offline='(version 1) (allow default) (deny network*)'
/usr/bin/sandbox-exec -p "$offline" python3 -B scripts/package-footprint/run.py
python3 -B tests/package-footprint/run.py
```

The run used a release compiler built from the compiler sources at
`ef229816697335c0f5ce4f30ea3ec7bd68f55baa`. The compiler's SHA-256 was
`fd4fd2e54f4ee325ce868e70e8b4e284602e30e10557ca6cf4a43b1600bc9522`.
The [native driver](../../src/adr_0040_compiler_distribution.rs) used
Apple Clang 21.0.0, `-std=c11 -O2` and the macOS 27.2 SDK on macOS
27.0.1. The target was `aarch64-apple-darwin`.

## What changed in the linked image?

Base64 0.1.0 had 1,082 bytes of Alunan source and a 44-byte manifest.
The local JSON archive took 1,245 bytes. Each of the
[five rounds](../../scripts/package-footprint/results.txt) produced the
same sizes and hashes for each case.

| Program | Executable, bytes | Code, bytes | Direct imports |
| --- | ---: | ---: | --- |
| Core | 33,432 | 128 | `_strlen` |
| Base64 declared | 33,432 | 128 | `_strlen` |
| Base64 called | 33,560 | 388 | `_strlen`, `___stack_chk_guard`, `___stack_chk_fail` |

The core build had no vendor directory or registry. All three host plans
borrowed the arguments and requested no services. The
[object checks](../../scripts/package-footprint/README.md) found only
libSystem and no direct heap, filesystem or network imports.
Argument indexing calls `strlen`. Clang added stack protection for
the encoder caller's 64-byte buffer.

The extra 260 code bytes include the caller and its error handling.
They fit in the existing 16,384-byte text segment. The file grew by
128 bytes in `__LINKEDIT`. These counts exclude memory used by the
loader and system libraries.

## Install and upgrade the client

The [installation test](../../tests/package-footprint/run.py) stages the
release compiler, the index tool, local archives and two copies of the
client with separate locks and receipts. It changes the client's editable
`roles` path to `vendor/roles` with `vendored = true`. The
[resolver](../../src/adr_0068_packages.rs) pins all three libraries.
Search for `let pin = vendored` to follow the transitive dependencies.
The checkout's original lock describes editable paths and cannot replace
either generated lock.

The test deletes the publishing directories before unpacking the private
archive. Restore rejects a missing Base64 archive and the old receipt
for the upgrade. After restoration the test deletes the index and moves
the installation. Separate `check --locked` runs exit 2 without the lock
and without the vendored Base64 directory.

The fixture upgrades `roles` from 0.1.0 to 0.2.0 and changes `read` to
`view`. Only the version and BLAKE3 digest of `roles` changed in the lock.
Both native clients requested only `Stdout.line` through inherited stdout.
The interpreter ran the [comparison entry point](../../tests/conformance/modules/client/src/bin/compare.alu)
with `PATH=/nonexistent`. Each version accepted its own encoded
label and rejected the other. After deleting the compiler and application
trees, the test ran both executables in a new directory.

| roles | Vendored files, bytes | Executable, bytes | Standalone stdout |
| --- | ---: | ---: | --- |
| 0.1.0 | 3,526 | 50,248 | `cmVhZA==\n` |
| 0.2.0 | 3,526 | 50,248 | `dmlldw==\n` |

Both clients linked only `/usr/lib/libSystem.B.dylib`. The test uses
`sandbox-exec` to deny its subprocesses network access and checkout reads.
The 37,705,072-byte compiler and Apple's installed tools ran on one Mac.
The test adds the index tool and application to a private archive.
The [release packager](../../scripts/package-macos.py) ships neither.
The full release archive and installation on a second Mac remain untested.
