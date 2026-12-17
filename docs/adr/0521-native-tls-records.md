# 0521. Test an optional native TLS record provider

Proposed for Wave 3. Keep HTTPS out of the CLI until Alunan can admit
the provider and enforce its grants. No host binding changes here.

## Can the client send a request to the wrong peer?

Search the local experiment for the first application write. Then check
what would happen if a native Alunan command linked the same libraries.

```sh
rg -n 'SSL_connect|SSL_write|SSL_set1_host|SSL_VERIFY_PEER|offered|peer.request' tests/tls-provider
rg -n 'Resolve.lookup|NetConnect.open|WallNow.now|Entropy.fill' src/adr_0071_host_environments/bindings.rs
rg -n 'linked::verify|unit.link|fs::rename' src/adr_0058_tooling_defaults.rs
rg -n 'libSystem|unexpected native library|unexpected native import' src/adr_0071_host_environments/linked.rs
```

In the [C client](../../tests/tls-provider/client.c), only a successful
`SSL_connect` and the peer checks can advance the session to `REQUEST`.
The [driver](../../tests/tls-provider/client.go) drains the final flight
before the next step. The [Go peer](../../tests/tls-provider/peer_test.go)
independently counts decrypted bytes.

Run `sh tests/tls-provider/check.sh` with the
[test dependencies](../research/tls-provider-native.md). The peer saw
`fetch.test` in SNI and the exact 36-byte request on success. A wrong
issuer, wrong DNS name, common name alone and both invalid times each
gave zero bytes at both ends. The client accepted a clean close and
rejected a cut record after 38 authenticated response bytes.

Go builds the test binary outside Alunan.
Follow [the linker](../../src/adr_0058_tooling_defaults.rs) to
[the import check](../../src/adr_0071_host_environments/linked.rs).
On arm64 macOS it permits only `libSystem`. Neither Linux profile admits
`libssl` or `libcrypto`. The check precedes publication of the executable.

## Why the Rust route stops

[ADR 0520](0520-rust-tls-client.md) records the rustls and ring refusals.
The [embedded-tls 0.19.0 check](../research/tls-provider-rust.md)
found build scripts in two mandatory dependencies at the versions in
the published lock. The local cache lacks the client itself. Even with
a script-free graph, its `rustpki` verifier can accept a common name
after a DNS subject alternative name mismatch. Keep both the
[metadata check](../../src/adr_0091_cargo_integration/metadata.rs)
and the [unit check](../../src/adr_0091_cargo_integration/bridge/units.rs).

## Decision

Build the next experiment as an optional native host with OpenSSL 3.5
LTS. Keep [TCP](0150-resolved-tcp.md), deadlines and HTTP in Alunan.
The host owns one TLS 1.3 session and a bounded
[BIO pair](https://docs.openssl.org/3.5/man3/BIO_s_bio/). Give it
ciphertext, never a socket or resolver handle. A reader can still find
every network wait in Alunan. To check trust and randomness the reader
must also follow the native adapter into the selected OpenSSL build.
That code has process authority.

1. Match the requested DNS name and effective port against
   `ALUNAN_RESOLVE` before lookup. Check each answer against
   `ALUNAN_CONNECT`. Derive [SNI and certificate identity](https://docs.openssl.org/3.5/man3/SSL_set1_host/)
   and HTTP Host from the same origin. Reject a redirect outside that
   origin before lookup, reuse or another write.
2. Require an explicit root certificate. Grant reads separately if
   the root comes from a file. Parse the entire input into a fresh store.
   Reject empty or invalid input. Load no system roots. Require
   [peer verification](https://docs.openssl.org/3.5/man3/SSL_CTX_set_verify/)
   and a DNS subject alternative name. Set the
   [verification time](https://docs.openssl.org/3.5/man3/X509_VERIFY_PARAM_set_flags/)
   from checked [WallNow](0118-clock-domains.md) seconds before each
   handshake step. Fail on clock error or a value outside the supported
   range. Disable resumption and early data.
3. Allow application writes only after the handshake succeeds with a
   verified certificate and Alunan sends the final handshake flight.
   [A verification result alone](https://docs.openssl.org/3.5/man3/SSL_get_verify_result/)
   can report success when the peer sent no certificate.
4. Drain output before waiting for input. Keep unsent ciphertext across
   short writes. Copy one bounded plaintext chunk into session storage
   for [write retries](https://docs.openssl.org/3.5/man3/SSL_write/).
   OpenSSL can require the same buffer after a wait. No Alunan loan
   survives the call. Use one deadline per phase. On normal close,
   exchange [close alerts](https://docs.openssl.org/3.5/man3/SSL_shutdown/).
   Treat premature EOF as truncation. Release the session on every
   ordinary exit and leave socket close to the TCP scope.

## What blocks admission

Start with the [native dependency check](../research/tls-provider-link.md).
Pin the library sources, build tools, configuration and outputs for each
target in the compiler distribution. Inspect the adapter and its
dependencies separately, then the final executable. A library name
cannot prove which files the library opens. Keep Cargo admission and
the import rules for ordinary programs unchanged.

Require an explicit TLS host grant for the reviewed provider. Declare
its allocation, internal clock reads and OS entropy use. Keep the
caller's `WallNow` request for certificate checks separate. Show both
in the host explanation. A Rust entropy grant cannot authorize a native host.
Reject unsupported targets, missing authority and changed inputs in
check, build and run. Deny missing launch grants before any connection.
Verify that commands without TLS acquire no new imports.

Then run the [live exchange checks](0520-rust-tls-client.md#evidence-needed-before-https)
on arm64 macOS and both Linux targets. The library test cannot establish
destination enforcement, timeouts, cancellation or cleanup in Alunan.
