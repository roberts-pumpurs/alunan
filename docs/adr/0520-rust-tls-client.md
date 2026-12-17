# 0520. Keep TCP in Alunan and use Rust for TLS records

Proposed for the native Wave 3 client. Build admission blocks the first
handshake. No TLS implementation or new grant ships with this decision.

## Question

Does the [named client](../../examples/websocket/src/bin/named.alu)
authenticate the requested name before it sends its HTTP upgrade?

```sh
rg -n 'withResolvedConnection|connected|request.send' examples/websocket/src/bin
rg -n 'resolver_grants|matches_grant|visit\(' src/adr_0071_host_environments/network.c
rg -n 'custom-build|refusals|unapproved Rust build step' src/adr_0091_cargo_integration
rg -n 'check_imports|native_entropy|CCRandomGenerateBytes|getentropy|syscall' src/adr_0091_cargo_integration/bridge.rs src/adr_0071_host_environments/linked.rs
```

No. Follow `connected` to `request.send`. The current WebSocket client
sends cleartext. The [TCP provider](0150-resolved-tcp.md) checks
addresses and ports. It has no evidence about the peer's certificate.
For HTTPS, keep the first plaintext write visible in the callback and
require a successful handshake before that write. WebSocket upgrades
still need their own tests.

## Why the build stops

The [offline probe](../research/tls-probe.md) selects rustls 0.23.46
with defaults off and `std` and `ring` on. The
[metadata reader](../../src/adr_0091_cargo_integration/metadata.rs)
rejects a package with a `custom-build` target and stops walking that
path. Even the [empty main selected without read_buf](https://github.com/rustls/rustls/blob/f04804fa13341a9b1dc02b5d1dd8a746f2c4b7fb/rustls/build.rs)
is a host executable. A separate locked request for ring 0.17.14
fails at its own script, which builds native objects. Cargo also
reports a build script for libc 0.2.191. Neither walk gets that far.
A Rust lock or an entropy grant cannot admit any of these scripts.

Keep [0098](0090_rust_support/0098-build-execution.md). The
[unit check](../../src/adr_0091_cargo_integration/bridge/units.rs)
also rejects host steps before rustdoc or compilation. Removing the
metadata refusal alone would leave that check in place.

First check whether a maintained release has an entirely script-free
graph, including its provider and target dependencies. Changing only
the crypto provider leaves rustls's script. Do not strip scripts or link
an opaque archive. If the selected versions must stay, require a separate
decision before executing any host step. Pin host tools, target, features,
sources, environment, writable outputs and external access. Enforce those
limits, then verify generated headers, native objects, link directives
and unit provenance on clean and cached builds. Refuse unsupported hosts.
A platform TLS service would move the review to a new host provider.
It would still have to prove explicit trust, time and entropy control.

## What else must pass

* Use one local wrapper as the root's sole Rust edge. Require
  [std on every incoming path](0179-native-rust-std.md), `native-std = true`
  and `allocator = "system"`. Declare `Foreign<rust::tls>`, `Abort`, `Stall`,
  `Alloc<rust::system>` and `Free<rust::system>` for the owner lifecycle.
  Foreign code retains process authority.
* Require the [graph grant](0251-rust-entropy-graph.md) for native Rust
  randomness. Bind `native-entropy.graph` to the wrapper. Review the
  matching lock, registry checksums, active edges and features before
  pinning `blake3`. Pin [local inputs](0258-rust-entropy-sources.md)
  in `sources`. Check those files and
  [recorded environment names](0267-rust-entropy-environment.md)
  in both compilations. A direct grant excludes dependencies.
* Audit the [isolated Rust link](../../src/adr_0091_cargo_integration/bridge.rs)
  and the [final executable](../../src/adr_0058_tooling_defaults.rs)
  on arm64 macOS, arm64 Linux and x86-64 Linux. Check libraries and
  symbols against [linked.rs](../../src/adr_0071_host_environments/linked.rs).
  Reject unexpected imports even when the host uses the same service.
  No TLS link has run.

In particular, replacing `CryptoProvider.secure_random` misses
[ring key exchange](https://github.com/rustls/rustls/blob/f04804fa13341a9b1dc02b5d1dd8a746f2c4b7fb/rustls/src/crypto/ring/kx.rs#L43-L46).
It constructs its own `SystemRandom`. Alunan's `Entropy.fill` does
not supply those bytes. The [getrandom 0.2.17 backends](https://docs.rs/getrandom/0.2.17/getrandom/)
expose two review problems.

| Target | Source evidence to check against a future link |
| --- | --- |
| macOS | Rust's grant permits `CCRandomGenerateBytes`. A live `getentropy` import would fail the isolated check even if Alunan uses `Entropy`. |
| Linux | The [system call](https://github.com/rust-random/getrandom/blob/b625985d852600a3eeb68556811e59e7c9a6a098/src/util_libc.rs#L151-L161) uses `syscall`, already allowed for std. A file fallback can poll `/dev/random` and read `/dev/urandom`. The Rust grant admits `poll` only with a `getrandom` import. |

A symbol list cannot prove that the grant controls every draw. Require
evidence for the provider's actual paths and rejection with the grant
removed. Keep the client blocked if either check fails. Do not add a
dummy host call to obtain an import.

## First exchange

Use the [record interfaces](../research/tls-interfaces.md) for one
TLS 1.3 connection to a fixed HTTPS origin. Give Rust no socket or
resolver handle. A blocking Rust stream would hide waits and short
writes from the Alunan caller.

1. Bind the origin's DNS name and effective port to the launch policy.
   Use the same name for SNI, [certificate identity](https://www.rfc-editor.org/rfc/rfc9525.html#section-6.1.1)
   and HTTP Host, with the port in Host when required. For the first
   loopback test, fix the origin and grant its numeric endpoint to
   `withConnection`. For arbitrary URLs, require a checked match against
   `ALUNAN_RESOLVE` before lookup. Today's `withResolvedConnection` takes
   no requested name and lends only a stream. It cannot prove that match.
   Keep the separate `ALUNAN_CONNECT` check on every candidate address.
2. Inside the visitor, construct one [opaque owner](0132-rust-owners.md)
   and reserve `defer state.release()` immediately on success. Use separate
   calls for DER roots, DNS name and time. The [bridge](../../src/adr_0092_binding_generation/discovery.rs)
   accepts one owner and at most one byte input per call. It cannot
   return a replacement owner from such a call. Keep the state local,
   copy retained inputs and reject calls out of order. A reader must
   follow the Rust wrapper to see those state checks. Start with an
   empty root store. Reject malformed or missing roots. Read files only
   under an explicit grant. Keep rustls's standard chain and name checks.
3. Supply checked nonnegative Unix seconds from [WallNow.now](0118-clock-domains.md)
   to a connection-local time provider before processing each batch of
   records. Fail on clock error or a missing sample. Disable early data
   and resumption. Never queue plaintext while handshaking. Flush the
   client's final handshake flight before accepting the HTTP request.
4. Use `NetReceive.readBefore` and `NetSend.writeBefore` with `Suspend`.
   Set [read](0151-tcp-read-deadlines.md) and [write](0153-tcp-write-deadlines.md)
   deadlines once per phase. Preserve unread input and unsent ciphertext
   across partial calls. Drain pending output before waiting for input.
   Check counts against the loan before slicing. Bound buffers and stop
   on a stalled step. No Rust loan spans a wait.
5. Translate [RustError.Code](0128-rust-error-codes.md) and TCP errors
   into a fieldless exchange enum. Distinguish invalid roots, unknown
   issuer, name mismatch, certificate validity, clock, randomness,
   protocol, truncation, transport, timeout and cancellation.
   Unknown errors fail closed.
   On normal shutdown drain `close_notify` within the deadline. Reject
   [premature EOF](https://www.rfc-editor.org/rfc/rfc8446.html#section-6.1).
   On failure or cancellation stop application writes and return.
   The owner drops once. The TCP scope attempts close once and preserves
   the [visitor outcome alongside close failure](0145-typed-tcp-results.md).
   No retry after visitor entry. Abort has no cleanup guarantee.
   Deadlines cannot interrupt a blocking resolver or foreign call.

Resolve each redirect against the current URL before any new lookup,
connection, reuse or write. Reject downgrades and any change of host or
effective port under the single-origin policy, even at the same IP.
A broader policy needs a fresh grant check and fresh peer authentication
for each new origin. Never forward credentials across origins.

## Evidence needed before HTTPS

Remove each Rust manifest grant and change each pinned input separately.
Require locked check, build, run and host explanation to reject each
change. Verify that a denied build preserves the previous executable.
Omit each required network grant at launch and expect no connection.

After build and import admission, run an independent local TLS server
with a test CA. Verify SNI, the exact request and a fragmented response
under short reads and writes. Change only the issuer, then only the
certificate's DNS name, then the time across both validity bounds. Require
distinct failures. Observe zero plaintext at the client's application
write boundary and zero decrypted request bytes at the peer on each
failure. Handshake records and alerts can still cross the wire.

Redirect to a second listener outside the grant. Require no lookup for
the denied name and no connection at that listener. Test a denied
numeric answer separately. Stall and cancel during handshake, upload
and response. Inject a failed close and a truncated record. Count owner
drops and socket closes on each ordinary exit. Check that the next
exchange can acquire the slot. These tests remain open.
