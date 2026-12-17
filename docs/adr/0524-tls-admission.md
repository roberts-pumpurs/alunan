# 0524. Check the arm64 macOS TLS client in isolation

## Can the TLS client use the caller's clock and entropy grants?

No. The [test client](../../tests/tls-provider/client.c) takes a
certificate time in `start`. OpenSSL also reads its own clocks and
draws random bytes through `CCRandomGenerateBytes`.

```sh
rg -n 'fetch.test|X509_VERIFY_PARAM_set_time|SSL_connect|SSL_write' tests/tls-provider/client.c
rg -n 'C.start|C.step|pending|drain' tests/tls-provider/client.go
rg -n 'CCRandom|_time$|gettimeofday|sysctlbyname' tests/tls-provider/memory-client.imports
rg -n 'CCRandom|native_entropy|Entropy|WallNow' src/adr_0071_host_environments/linked.rs
```

Follow `step` through `HANDSHAKE` and `REQUEST`. The client fixes the
name to `fetch.test` and writes its own HTTP request. The [Go caller](../../tests/tls-provider/client.go)
drains the handshake output between those calls. To find the internal
clock reads, follow [session creation and reseeding](../research/tls-client-inputs.md#remaining-imports)
in the patched OpenSSL tree. The import names alone cannot tell you
which paths ran or what libSystem did.

## Decision

Keep the [provider check](../../tests/tls-provider/admit.py) outside
the compiler. Use the parent directory of the [memory build](../research/tls-client-inputs.md#reproduce-the-memory-build)
as `work`. It must contain both `openssl-3.5.10.tar.gz` and
`openssl-3.5.10/`.

```sh
ALUNAN_TLS_APPROVAL=openssl-3.5.10-memory-v1 python3 -B tests/tls-provider/admit.py "$work" aarch64-apple-darwin
python3 -B tests/tls-provider/test_admission.py "$work"
```

The approval selects one review for this check. It grants no Alunan
program access to TLS. The review covers random draws, internal clocks,
CPU and process queries, allocation, thread state, synchronization,
execution contexts, cleanup, and abort. Native code retains process
authority.

```sh
rg -n 'PINS|check_config|check_sources|check_inputs|check_link|ROOTS' tests/tls-provider/admit.py
rg '  (fixture|parent|bin)/|  build/(Makefile|lib.*[.]a)$' tests/tls-provider/admission-inputs.sha256
```

The checker pins the [SHA-256 table](../../tests/tls-provider/admission-inputs.sha256).
Follow `check_inputs` to the release tarball, build script, patch,
adapter, generated files, build tools, and both static archives.
`check_sources` compares the selected source directories with the
tarball except where the table pins patched or generated files.
`check_config` replaces the build directory in two Perl files and
sorts the Makefile's `DEPS` names before hashing. It executes neither
Perl file. These checks identify the files present today. They cannot
prove which tools or inputs produced an existing archive.

`check_link` uses the pinned Xcode tools, Clang 21 headers, and macOS
27.2 SDK inputs. It links the four client entry points without Go and
strips unused code. It requires only libSystem and exactly the
[reviewed direct imports](../../tests/tls-provider/memory-client.imports).
The checker never runs the linked client. A different adapter or link
can retain other archive members and needs a new review.

On arm64 macOS, I linked the same client object and archives twice.
With `-dead_strip`, `nm -guj` listed all 71 reviewed names and no
others. Removing only that flag left 83 names, including `_opendir`,
`_readdir`, and `_closedir`. The second link map retained
`_OPENSSL_DIR_read`. Matching archive digests alone would accept both
links. The checker rejected the link without `-dead_strip`.
A clean offline rebuild from the pinned tarball reproduced both
archive digests. The generated Makefiles differed only in the order of
the `DEPS` entries.

## What still blocks an Alunan caller?

```sh
rg -n 'fn validate_bindings|fn explain' src/adr_0071_host_environments/mod.rs
rg -n 'fn admit|fn identity' src/adr_0074_trusted_declarations.rs
rg -n 'build_program|linked::verify|unit.link|fs::rename' src/adr_0058_tooling_defaults.rs
```

First define a source operation that takes a checked peer name, DER
root, and verification time and leaves transport and HTTP with the
caller. Bind that operation to a reviewed adapter and a separate TLS
grant. Darwin `Entropy.fill` uses `getentropy`. The Rust bridge's
`native_entropy` grant covers only its own dependency.

The [binding check](../../src/adr_0071_host_environments/mod.rs)
must require the TLS grant and target inputs in `check`, `build`,
`run`, and `explain --host`. Show the provider's authority separately
from the caller's `WallNow`. Verify the isolated provider and the
[final executable](../../src/adr_0058_tooling_defaults.rs) before
publication, including on cache hits. Keep the [live exchange tests](0520-rust-tls-client.md#evidence-needed-before-https)
open. No Alunan command links this client.
