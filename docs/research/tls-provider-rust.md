# Can embedded-tls authenticate the HTTPS peer under Alunan admission?

Reject [embedded-tls 0.19.0] for the [document client](../roadmap.md#document-client-progress).
Its published dependency versions require host execution. Its Rust
verifier can accept a common name after a DNS subject alternative name
fails to match. Either result rules out this configuration under
[ADR 0520](../adr/0520-rust-tls-client.md). This review covers one
release.

## Which packages need host execution?

The project published 0.18.0 in January 2026 and 0.19.0 in June.
The [release notes] describe the RustCrypto verifier. The project still
describes the client as work in progress.

The [manifest] sets `build = false`. Disable the defaults `std`, `log`
and `tokio`. Select only `rustpki`, which enables `der` and `const-oid`.
This leaves P-256 verification enabled without the optional RSA, P-384
or Ed25519 implementations. The other verifier, `webpki`, depends on
[rustls-webpki 0.101.7], which requires ring. The first three dependencies
in the table apply even with both verifiers disabled.

| Path from embedded-tls | Evidence for the versions in the [published lock] |
| --- | --- |
| `generic-array ^0.14` | Cargo reports `custom-build` for [0.14.7](https://docs.rs/crate/generic-array/0.14.7/source/build.rs). |
| `portable-atomic ^1.6.0` | Cargo reports `custom-build` for [1.13.1](https://docs.rs/crate/portable-atomic/1.13.1/source/Cargo.toml#17). |
| `heapless ^0.9` | The [0.9.3 manifest](https://docs.rs/crate/heapless/0.9.3/source/Cargo.toml#22) declares `build.rs`. |
| `rustpki` through `der` with `derive` | [der 0.8.0](https://docs.rs/crate/der/0.8.0/source/Cargo.toml#68) enables [der_derive 0.8.0](https://docs.rs/crate/der_derive/0.8.0/source/Cargo.toml#49), a procedural macro. |

[Package::library](../../src/adr_0091_cargo_integration/metadata.rs)
rejects both target kinds on reachable dependencies. The
[unit check](../../src/adr_0091_cargo_integration/bridge/units.rs)
also rejects unapproved host steps. An entropy grant changes neither check.
The published lock includes development dependencies and does not pin
a downstream consumer. The table covers only the named paths.

## Reproduce the offline check

Run the [metadata probe](../../tests/tls-provider/rust/metadata.py)
from the repository root. Set `CARGO` to select a Cargo executable.
The local run used `/etc/profiles/per-user/rob/bin/cargo`.

```sh
python3 -IB tests/tls-provider/rust/metadata.py
```

The probe makes two independent requests with
`cargo metadata --offline --format-version 1 --filter-platform aarch64-apple-darwin`.
It prints build scripts and procedural macros. Its exit status reports
Cargo resolution errors. It never compiles a dependency.

At `fee66799c35b7aa7c12339e346f0abf2e12c978e`, Cargo 1.99.1 resolved
the first request with defaults off. Both cached archive SHA-256 values
matched the published lock. The second request for `=0.19.0` exited 101.

```text
release-deps
generic-array 0.14.7 custom-build
portable-atomic 1.13.1 custom-build
client
error: no matching package named `embedded-tls` found
```

The first missing input is the [registry index entry] for embedded-tls.
The cache also lacks its archive. No full client lock, Alunan refusal,
native link or peer test came from this run.

## What does the verifier establish?

- **Identity.** Set [with_server_name] to the granted origin's DNS name.
  [ClientHello] sends it as SNI. [open] passes it to the verifier when
  available. [tls_hostname_match] tries each DNS SAN, then consults the
  common name even if the SAN list was nonempty. That contradicts the
  comment above the function and [RFC 9525].
- **Chain and time.** [CertVerifier] takes one explicit CA certificate.
  It walks the supplied chain backwards and checks each child's signature
  with the previous public key. The [pair check] does not enforce the
  [CA basic constraint] on intermediates. It checks both validity bounds
  only when [TlsClock::now] returns `Some`. This static method has no
  connection argument. A missing or failed `WallNow` sample must stop
  the exchange before processing records. Name and date failures both
  return `InvalidCertificate`.
- **Handshake.** [verify_signature] checks the server's TLS 1.3
  CertificateVerify signature over the context and transcript hash
  with the leaf key. [process_server_verify] checks Finished separately.
  The [default provider method] returns an error, in which case the
  connection skips the verifier calls. Selecting `rustpki` alone installs
  no verifier. Require successful chain, name, CertificateVerify and
  Finished checks before the first HTTP write.

## What would the bridge have to own?

[ClientHello] uses the provider's `CryptoRngCore` for both `fill_bytes`
and `EphemeralSecret::random`. Neither call returns an entropy error.
The [bridge](../../src/adr_0092_binding_generation/discovery.rs) can lend
one byte slice alongside an owner per call. It cannot supply an Alunan
randomness callback. A wrapper would need to account for every draw and
fail on entropy exhaustion. Native Rust randomness still requires the
[reviewed graph grant](../adr/0251-rust-entropy-graph.md) and import checks.

Both [blocking open][open] and [async open] drive the handshake through
a transport and borrow two record buffers. A call-scoped loan cannot
back the [Rust owner](../adr/0132-rust-owners.md) across waits. The
wrapper would need owned storage and a way to resume after partial I/O.
Keep sockets, DNS, deadlines and cancellation in Alunan. Keep the
[wrapper grants](../adr/0520-rust-tls-client.md#what-else-must-pass)
for native std, the system allocator and foreign calls even with the
client's `std` feature off. Reserve `defer state.release()` as soon as
construction succeeds. No adapter was built.

[embedded-tls 0.19.0]: https://docs.rs/crate/embedded-tls/0.19.0
[release notes]: https://docs.rs/crate/embedded-tls/0.19.0/source/CHANGELOG.md
[manifest]: https://docs.rs/crate/embedded-tls/0.19.0/source/Cargo.toml
[published lock]: https://docs.rs/crate/embedded-tls/0.19.0/source/Cargo.lock
[registry index entry]: https://index.crates.io/em/be/embedded-tls
[rustls-webpki 0.101.7]: https://docs.rs/crate/rustls-webpki/0.101.7/source/Cargo.toml
[with_server_name]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/config.rs#359
[ClientHello]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/handshake/client_hello.rs#46
[open]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/blocking.rs#96
[async open]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/asynch.rs#95
[tls_hostname_match]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/pki.rs#490
[RFC 9525]: https://www.rfc-editor.org/rfc/rfc9525.html#section-2-9
[CertVerifier]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/pki.rs#85
[pair check]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/pki.rs#292
[CA basic constraint]: https://www.rfc-editor.org/rfc/rfc5280.html#section-4.2.1.9
[TlsClock::now]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/config.rs#129
[verify_signature]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/pki.rs#136
[process_server_verify]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/connection.rs#438
[default provider method]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/config.rs#147
