# 0522. Keep the static TLS provider outside Alunan

## Can the document client use its entropy grant for OpenSSL?

No. On arm64 macOS, Alunan's native `Entropy.fill` calls `getentropy`.
OpenSSL 3.5.10 calls `CCRandomGenerateBytes` even with
`--with-rand-seed=getrandom`. The two calls have different owners.

```sh
rg -n 'Entropy.fill|WallNow.now' src/adr_0071_host_environments/bindings.rs
rg -n 'getentropy|clock_gettime' src/adr_0071_host_environments/native.c
rg -n 'CCRandomGenerateBytes|native_entropy|"Entropy"|difference' src/adr_0071_host_environments/linked.rs
rg -n 'with-rand-seed|CCRandomGenerateBytes|RESEED_ERROR|SSL_connect|SSL_write|peer.request' tests/tls-provider
```

Follow the [link check](../../src/adr_0071_host_environments/linked.rs)
from `verify` to `imports`. It checks library names and individual
imports. Only the Rust standard library branch can admit
`CCRandomGenerateBytes` under a reviewed Rust entropy grant. It cannot
authorize an independent C provider. The [build command](../../src/adr_0058_tooling_defaults.rs)
runs this check before it publishes a native executable.

## Decision

Keep the [pinned build](../research/tls-provider-build.md) as a
standalone test of [ADR 0521](0521-native-tls-records.md). Do not
link the archives into `fetch` or expand the import list for ordinary
programs. A successful handshake in the fixture grants no authority
to an Alunan program.

The [entropy test](../../tests/tls-provider/entropy_test.go) checks
both the first seed and a forced reseed after a successful seed.
Follow `seed_primary` in the [test fixture](../../tests/tls-provider/entropy.c)
to see when it arms the reseed. Both refusals stop setup before
the [client](../../tests/tls-provider/client.c) can offer a request.
The [independent peer](../../tests/tls-provider/peer_test.go) reads
zero request bytes in each case.

Static linking removes the dependency on installed OpenSSL libraries.
It also hides the provider from a search of dynamic library names.
To find its OS calls, follow the link map into the selected archive
members and inspect the linked imports. The Go test driver has its own
OS calls. Its import list alone cannot identify what the client needs.

The C link has just one library, `libSystem`. After the linker strips
unused code, the first disallowed import in sorted order is still
`CCRandomGenerateBytes`. OpenSSL's file store also retains `stat`,
`opendir`, `readdir` and `closedir`. The next build must remove or
confine that directory access. Do not grant the client a directory
just to verify a certificate supplied as bytes.

Before admission, bind the reviewed sources, tools, build options and
outputs to one target. Account for the provider's own entropy draws,
clock reads and allocations separately from certificate verification
time. Reject missing authority and changed inputs in check, build and
run. Keep the [live exchange checks](0520-rust-tls-client.md#evidence-needed-before-https)
open on macOS and both Linux targets.
