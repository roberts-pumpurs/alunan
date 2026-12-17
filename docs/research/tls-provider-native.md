# Can a native TLS client verify a peer before the first HTTP write?

Yes, in a standalone test. OpenSSL 3.5.8 and 3.6.5 each passed the
same eight subtests against Go 1.26.8 on arm64 macOS. Keep HTTPS
blocked in Alunan. The test links native libraries with process authority
outside the [build and entropy checks](../adr/0520-rust-tls-client.md).

## Reproduce the exchange

Run these commands at the repository root with Go, cgo, a C compiler,
pkg-config and OpenSSL 3 development files. The [script] builds a test
executable with a private cache and prints its dynamic dependencies.
It needs no Go modules or network access.

```sh
sh tests/tls-provider/check.sh
rg -n 'SSL_connect|SSL_write|offered|ReadFull|peer.request' tests/tls-provider
```

These were the Nix inputs on the test machine with Apple Clang 21.0.0.
The second run changes only the OpenSSL package.

```sh
export PATH=/nix/store/fc7bj1azw5i0nc3lg415c7r7i1mg8ykn-go-1.26.8/bin:/nix/store/1allpgnx9xs7wwkwjg1nrwcfzpqpwb1r-pkg-config-0.29.2/bin:$PATH
export PKG_CONFIG_PATH=/nix/store/34b3165np916braz411gcqzd16rwcayz-openssl-3.6.5-dev/lib/pkgconfig
sh tests/tls-provider/check.sh
PKG_CONFIG_PATH=/nix/store/k3x2i3dc9i95qqh43wf2i2byl5fwc80s-openssl-3.5.8-dev/lib/pkgconfig sh tests/tls-provider/check.sh
```

## What crossed the connection?

The [C client] accepts a single DER root and a nonnegative verification
time. It rejects missing, incomplete and trailing certificate data.
Each connection starts with a fresh context. The client enables
[peer verification] and sets [SNI and the reference name] to
`fetch.test`. It disables wildcards and [common name fallback].
The [Go peer] puts the correct CA in [SSL_CERT_FILE] so a client that
loads the default file would accept the wrong-root case.

The [driver] drains the client's final handshake records before it
calls `step` again. The only `SSL_write` follows a full TLS 1.3 handshake.
The client counts the plaintext offered to that call. The peer counts
what [crypto/tls] returns to `io.ReadFull`. All seven connections used
TLS 1.3 and sent the expected SNI.

| Input | Client result | Request bytes offered | Request bytes decrypted | Response bytes decrypted |
| --- | --- | ---: | ---: | ---: |
| Trusted leaf at 2030-01-01 00:00 UTC | closed | 36 | 36 | 40 |
| Different root | issuer | 0 | 0 | 0 |
| DNS SAN of `other.test` | name | 0 | 0 | 0 |
| Matching common name without a SAN | name | 0 | 0 | 0 |
| One second before leaf validity | not yet valid | 0 | 0 | 0 |
| One second after leaf validity | expired | 0 | 0 | 0 |
| Last byte of the body record missing | truncated | 36 | 36 | 38 |

The time cases change only the [verification time]. The root stays valid.
Go received a remote TLS alert on every denial. With OpenSSL 3.6.5's
[middlebox compatibility] enabled, the wrong-root case sent a plaintext
alert and Go reported a bad record MAC. Clearing that option let Go
authenticate the alert.

The peer compares the entire request with
`GET / HTTP/1.1\r\nHost: fetch.test\r\n\r\n`. It sends the response
header and `ok` in separate writes. On clean [shutdown], both sides
receive `close_notify` before the pipe closes. The cut record produces
[unexpected EOF] and releases only the authenticated header.

## What would Alunan have to admit?

The client has no socket. A [BIO pair] holds 64 bytes per direction.
The driver transfers at most 17 bytes per BIO call and reads ahead
up to 16 KiB on [net.Pipe] so the peer can finish its handshake flight.
The client reserves 128 bytes for the response. These limits exclude
library allocations. The test uses a fixed clock, fresh keys and no
session reuse. It covers neither revocation nor a live clock, TCP
deadlines, cancellation, redirects or grant enforcement.

The 3.6.5 executable links `libssl.3.dylib` and `libcrypto.3.dylib`.
The matching CLI reports OS-specific [entropy seeding]. The library
imports `CCRandomGenerateBytes`, `dlopen`, `open` and `time`.

```sh
/nix/store/kn5jqhs4988bi664mmbv20fzz67gj8rd-openssl-3.6.5-bin/bin/openssl version -a
nm -u "$(pkg-config --variable=libdir libcrypto)/libcrypto.3.dylib" | grep -E 'CCRandom|dlopen|_open$|_time$'
```

Imports cannot identify which calls the handshake made. The client
disables automatic [configuration loading] but still relies on OpenSSL
for random bytes. It never calls Alunan's `Entropy.fill`. A native
provider needs a review of the libraries, providers and imports on
each target, plus evidence that denying entropy prevents the handshake.
This test supplies no Linux or Alunan link evidence.

[script]: ../../tests/tls-provider/check.sh
[C client]: ../../tests/tls-provider/client.c
[driver]: ../../tests/tls-provider/client.go
[Go peer]: ../../tests/tls-provider/peer_test.go
[peer verification]: https://docs.openssl.org/3.6/man3/SSL_CTX_set_verify/
[SNI and the reference name]: https://docs.openssl.org/3.6/man3/SSL_set1_host/
[common name fallback]: https://docs.openssl.org/3.6/man3/X509_check_host/
[SSL_CERT_FILE]: https://docs.openssl.org/3.6/man3/SSL_CTX_load_verify_locations/
[crypto/tls]: https://pkg.go.dev/crypto/tls#Conn.Read
[verification time]: https://docs.openssl.org/3.6/man3/X509_VERIFY_PARAM_set_flags/
[middlebox compatibility]: https://docs.openssl.org/3.6/man3/SSL_CTX_set_options/
[shutdown]: https://docs.openssl.org/3.6/man3/SSL_shutdown/
[unexpected EOF]: https://docs.openssl.org/3.6/man3/SSL_get_error/
[BIO pair]: https://docs.openssl.org/3.6/man3/BIO_s_bio/
[net.Pipe]: https://pkg.go.dev/net#Pipe
[entropy seeding]: https://docs.openssl.org/3.6/man7/EVP_RAND-SEED-SRC/
[configuration loading]: https://docs.openssl.org/3.6/man3/OPENSSL_init_crypto/
