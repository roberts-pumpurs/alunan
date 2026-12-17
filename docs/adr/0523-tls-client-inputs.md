# 0523. Verify TLS peers without directory or environment access

## Can `SSL_CERT_FILE` supply trust when the caller gives the wrong root?

No. The [peer test](../../tests/tls-provider/peer_test.go) puts the
right CA in `SSL_CERT_FILE` and passes a different CA to the client.
The client reports an issuer error. The peer decrypts zero HTTP bytes.

```sh
rg -n 'SSL_CERT_FILE|wrong-root|peer.request' tests/tls-provider/peer_test.go
rg -n 'd2i_X509|X509_STORE_add_cert|SSL_set1_host|set_time|SSL_connect|SSL_write' tests/tls-provider/client.c
rg -n 'memory|client.imports|dead_strip' tests/tls-provider/*.sh
rg -n 'CCRandomGenerateBytes|native_entropy|"Entropy"|"WallNow"|difference' src/adr_0071_host_environments/linked.rs
```

Follow `start` in the [client](../../tests/tls-provider/client.c). It
consumes one DER certificate, adds it to a fresh store and sets the
DNS name and verification time. Follow `step` to see which checks
precede the first write. The wrong-root test alone cannot tell you
whether OpenSSL looked at the environment or listed a directory.

## Decision

Use the optional [memory build](../research/tls-client-inputs.md) for
the next arm64 macOS client experiment. Keep the unmodified OpenSSL
build from [ADR 0522](0522-static-tls-provider.md) as the comparison.
Neither build enters `fetch`.

The [build patch](../../tests/tls-provider/openssl-3.5.10-memory.patch)
removes the file store and the two configuration commands that enumerate
CA directories. It also removes environment overrides, including the
ARM CPU override that bypasses OpenSSL's configuration reader. The
client cannot load a CA directory or honor those overrides. Recheck
the patch against each release.

The [inspection script](../../tests/tls-provider/inspect.sh) links the
same client object a second time without Go. Follow the four retained
entry points in `client.map` and read `client.imports` to see which
libSystem functions the static libraries reference. The script rejects
any difference from the [reviewed names](../../tests/tls-provider/memory-client.imports).
The Go driver has its own file and environment access. Checking its
executable alone would attribute those imports to the client.

## What still blocks admission

The [native import check](../../src/adr_0071_host_environments/linked.rs)
would reject `CCRandomGenerateBytes` first. The Darwin `Entropy` binding
uses `getentropy`. Only the Rust standard library branch recognizes
`CCRandomGenerateBytes` under its own grant. A caller's certificate
time also leaves OpenSSL's internal clock reads intact.

Before linking this provider into Alunan, bind its reviewed sources,
build inputs and outputs to the target. Account for the provider's
[remaining imports](../research/tls-client-inputs.md#remaining-imports)
independently of the caller. Reject a missing grant or changed input
in check, build and run. The [live client checks](0520-rust-tls-client.md#evidence-needed-before-https)
remain open on arm64 macOS, arm64 Linux and x86-64 Linux.
