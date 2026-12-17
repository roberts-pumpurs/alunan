# Can Alunan supply every input to a Rust TLS client?

Defer HTTPS for [the fetch command](../general-purpose.md#wave-3-fetch-a-document).
rustls 0.23.46 can process records without a socket and verify
a DNS name against supplied roots at a supplied time. Its ring 0.17.14
provider obtains its own entropy for key exchange. Alunan also rejects
both crates' build scripts. A Rust wrapper alone cannot fix either issue.

This source review follows a full TLS 1.3 client handshake with server
authentication. The [rustls manifest] lists AWS-LC among the defaults.
For the ring path, disable default features and select `std` and `ring`.
The [locked Alunan probe](tls-probe.md) selects ring 0.17.14,
rustls-pki-types 1.16.0 and getrandom 0.2.17. The probe stops at
metadata admission. No TLS build, link or peer test ran.

## Who supplies the random bytes?

Follow [ClientConnection::new] through `ConnectionCore::for_client`.
Construction starts the handshake before the caller supplies any records.

1. [ClientHelloInput] takes the session ID, extension order seed and
   client random from [CryptoProvider::secure_random]. The [ring provider]
   uses `SystemRandom`. A replacement must implement `SecureRandom` and
   live behind a `&'static` reference. An Alunan byte loan expires on return.
2. [initial_key_share] calls `group.start()`. The group receives no random
   source. All three ring groups use [KxGroup::start], which creates
   another `SystemRandom` and passes it to [EphemeralPrivateKey::generate].
   A [HelloRetryRequest] can trigger another key generation. Replacing
   `secure_random` leaves this path intact. The ring crate [seals its random trait]
   and maps system failures to `Unspecified`. The caller cannot recover
   an Alunan `RandomError` from that value.
3. With `std`, the [client builder] constructs [Resumption::default].
   [ClientSessionMemoryCache] allocates a [LimitedCache] with a
   [standard HashMap]. Rust can [seed the hasher](../adr/0232-rust-native-entropy.md)
   independently of the provider. Assigning `Resumption::disabled()` later
   prevents reuse but cannot guarantee that construction used no entropy.

On macOS, ring's `SystemRandom` calls [getrandom 0.2.17], which selects
`getentropy`. On Alunan's Linux architectures it can use a [system call]
or [fall back] to [device files]. Registering a custom getrandom function
does not override supported targets.

Alunan's [isolated link](../../src/adr_0091_cargo_integration/bridge.rs)
excludes host adapters. Its [import check](../../src/adr_0071_host_environments/linked.rs)
allows `CCRandomGenerateBytes` under the Darwin Rust entropy grant.
A surviving `getentropy` import would fail that check. Linux std already
allows `syscall`. The symbol cannot tell the checker which operation ran.
A [graph grant](../adr/0251-rust-entropy-graph.md) pins a reviewed dependency
graph and permits specific imports. It cannot route calls through
[Entropy.fill](../../src/library/fillAll.alu) or establish the final import
list without a link.

## What can the caller control?

- **Trust.** Start with `RootCertStore::empty()`. Require at least one
  trusted DER certificate. Call [RootCertStore::add] for each one and
  reject any parse error. The store owns the resulting anchors. The
  [client builder] installs the WebPKI verifier with
  `with_root_certificates`. This path performs no revocation check.
- **Identity.** Parse the intended host bytes as [DnsName], take an owned
  copy and pass `ServerName::DnsName` to `ClientConnection::new`.
  `ServerName::try_from` also accepts IP addresses. Keep the DNS identity
  separate from the resolved TCP address. Recheck the destination grant
  and identity for a redirect before sending a request.
- **Time.** Use [builder_with_details] with the explicit provider and an
  owned [TimeProvider]. Refresh its stored
  [WallNow](../../src/adr_0071_host_environments/services.alu) seconds
  before processing each batch of records. A [new session ticket] can
  request time even after the handshake. Reject negative seconds before
  constructing [UnixTime]. Keep clock errors distinct. A missing time gives
  `FailedToGetCurrentTime`. A constant test instant goes stale in a live
  connection.

Select `with_protocol_versions(&[&rustls::version::TLS13])`, then the
roots and `with_no_client_auth()`.
The [TLS 1.3 client] passes the chain, name and time to the [server verifier].
It also verifies the handshake signature and Finished message. Disable
resumption for this full-handshake case and keep early data off. Refuse
application writes until packet processing succeeds and
[is_handshaking] returns false. The [buffered writer] accepts plaintext
before that point.

## What fits through the bridge?

Who releases a Rust owner after a failed call? Where does the caller
translate an error code?

```sh
rg -n 'custom-build|pkg\.library|fn check_imports|fn publish' src/adr_0091_cargo_integration
rg -n 'fn owner|let \(owner, bytes\)|output\.owner|primitive\("u32"\)' src/adr_0092_binding_generation/discovery.rs
rg -n 'defer .*release|&mut state|RustError.Code|fn decode' examples/rust-{owner,pattern}/src
rg -n 'WallNow|Entropy|NetReceive|NetSend' src/adr_0071_host_environments/services.alu
```

[Package::library](../../src/adr_0091_cargo_integration/metadata.rs)
rejects a `custom-build` target before binding discovery. The
[rustls build script] has an empty main without `read_buf`, but the
target remains. The [ring manifest] declares a [build script] that
compiles native code with `cc`. Neither the [native std permission](../adr/0179-native-rust-std.md)
nor an entropy grant admits a build script.

The [signature limits](../../src/adr_0092_binding_generation/discovery.rs)
leave room for a wrapper with the following shape. An unreviewed call
requires `Foreign` for the Rust dependency, `Abort` and `Stall`. The
owner also needs `Alloc<rust::system>` and `Free<rust::system>`.

- Return a local public nongeneric struct as `Result<Client, u32>`.
  Rust boxes an [Unpin + 'static owner](../adr/0132-rust-owners.md) on
  success. Reserve `defer client.release()` immediately. Keep the loop
  in that scope. Alunan cannot name the owner in function signatures.
  Borrow it mutably for each operation. A call taking an owner cannot
  return a replacement owner.
- Each free function can take one additional byte slice. Stage roots,
  DNS bytes and checked time bytes in separate calls. Copy or parse each
  loan before returning. Reject incomplete setup before starting TLS.
  The bridge cannot pass a clock callback or a borrowed random source
  to a live provider.
- Keep TCP, cancellation and deadlines in Alunan. Drain [write_tls] into
  a mutable slice while `wants_write()` holds, starting with ClientHello.
  Preserve unsent bytes across
  [short writes](../../src/library/sendAll.alu). Use separate calls for
  plaintext reads and writes. When `wants_read()` holds, feed nonempty
  ciphertext to [read_tls]. Keep the unread suffix and call
  [process_new_packets] after each read. Check every count fits `u32`
  and the loan. Report readiness separately so zero stays a byte count.
  Drain pending plaintext before waiting for more input.
- Report actual transport EOF separately. An empty input can mark EOF
  in rustls. After draining plaintext, [the reader] distinguishes
  `WouldBlock`, a clean `close_notify` and `UnexpectedEof` on truncation.
  Use nonempty output buffers. Send and drain `close_notify` on orderly
  shutdown. Releasing the owner only drops Rust state.

[Result codes](../adr/0128-rust-error-codes.md) cross as
`RustError.Code(u32)`. Follow the [pattern decoder](../../examples/rust-pattern/src/lib.alu)
for the translation to an Alunan enum. Match [rustls errors] in Rust.
Give bad root input and invalid DNS syntax separate codes. Under
`InvalidCertificate`, distinguish `UnknownIssuer`, `NotValidForName`,
`Expired` and `NotValidYet`, including their context variants where present.
Keep `FailedToGetRandomBytes`, clock failure and other protocol failures
distinct. Unknown failures must stop the exchange. Keep transport errors
outside this mapping. A failed mutable call can change both state and
output. Discard its output and end the session on fatal errors.

## Would another interface help?

| Alternative | What still prevents a direct import |
| --- | --- |
| [UnbufferedClientConnection] without `std` | The client avoids the default session cache but uses the same key exchange. Rust must handle borrowed states, discard counts and transmission acknowledgement. |
| [AWS-LC provider] | Its random hook uses its own `SystemRandom`. Its classical groups reuse the same key exchange source with AWS-LC types. |
| [embedded-tls 0.19.0 provider] | The provider accepts a caller's random generator. Its [blocking connection] holds two borrowed buffers and drives socket I/O inside `open`. Its [WebPKI verifier] takes a CA and calls a static clock function. These interfaces need a separate ownership and verification review. |

Reconsider integration when a maintained provider can account for both
handshake randomness and ephemeral keys under Alunan's entropy authority,
and the entire build graph passes admission. Then test a trusted peer,
a wrong name, an unknown issuer, invalid dates and denied entropy. For
each failure, verify the peer received no HTTP bytes.

[rustls manifest]: https://docs.rs/crate/rustls/0.23.46/source/Cargo.toml#70
[ClientConnection::new]: https://docs.rs/crate/rustls/0.23.46/source/src/client/client_conn.rs#736
[ClientHelloInput]: https://docs.rs/crate/rustls/0.23.46/source/src/client/hs.rs#119
[CryptoProvider::secure_random]: https://docs.rs/crate/rustls/0.23.46/source/src/crypto/mod.rs#213
[ring provider]: https://docs.rs/crate/rustls/0.23.46/source/src/crypto/ring/mod.rs#32
[initial_key_share]: https://docs.rs/crate/rustls/0.23.46/source/src/client/tls13.rs#306
[KxGroup::start]: https://docs.rs/crate/rustls/0.23.46/source/src/crypto/ring/kx.rs#42
[EphemeralPrivateKey::generate]: https://docs.rs/crate/ring/0.17.14/source/src/agreement.rs#106
[HelloRetryRequest]: https://docs.rs/crate/rustls/0.23.46/source/src/client/hs.rs#1033
[seals its random trait]: https://docs.rs/crate/ring/0.17.14/source/src/rand.rs#23
[client builder]: https://docs.rs/crate/rustls/0.23.46/source/src/client/builder.rs#51
[Resumption::default]: https://docs.rs/crate/rustls/0.23.46/source/src/client/client_conn.rs#530
[ClientSessionMemoryCache]: https://docs.rs/crate/rustls/0.23.46/source/src/client/handy.rs#89
[LimitedCache]: https://docs.rs/crate/rustls/0.23.46/source/src/limited_cache.rs#68
[standard HashMap]: https://docs.rs/crate/rustls/0.23.46/source/src/lib.rs#708
[getrandom 0.2.17]: https://docs.rs/crate/getrandom/0.2.17/source/src/lib.rs#131
[system call]: https://docs.rs/crate/getrandom/0.2.17/source/src/util_libc.rs#153
[fall back]: https://docs.rs/crate/getrandom/0.2.17/source/src/linux_android_with_fallback.rs#9
[device files]: https://docs.rs/crate/getrandom/0.2.17/source/src/use_file.rs#69
[RootCertStore::add]: https://docs.rs/crate/rustls/0.23.46/source/src/webpki/anchors.rs#70
[DnsName]: https://docs.rs/crate/rustls-pki-types/1.16.0/source/src/server_name.rs#265
[builder_with_details]: https://docs.rs/crate/rustls/0.23.46/source/src/client/client_conn.rs#378
[TimeProvider]: https://docs.rs/crate/rustls/0.23.46/source/src/time_provider.rs#11
[UnixTime]: https://docs.rs/crate/rustls-pki-types/1.16.0/source/src/lib.rs#975
[new session ticket]: https://docs.rs/crate/rustls/0.23.46/source/src/client/tls13.rs#1517
[TLS 1.3 client]: https://docs.rs/crate/rustls/0.23.46/source/src/client/tls13.rs#1187
[server verifier]: https://docs.rs/crate/rustls/0.23.46/source/src/webpki/server_verifier.rs#263
[is_handshaking]: https://docs.rs/crate/rustls/0.23.46/source/src/common_state.rs#114
[buffered writer]: https://docs.rs/crate/rustls/0.23.46/source/src/conn.rs#322
[rustls build script]: https://docs.rs/crate/rustls/0.23.46/source/build.rs#7
[ring manifest]: https://docs.rs/crate/ring/0.17.14/source/Cargo.toml#17
[build script]: https://docs.rs/crate/ring/0.17.14/source/build.rs#513
[read_tls]: https://docs.rs/crate/rustls/0.23.46/source/src/conn.rs#784
[process_new_packets]: https://docs.rs/crate/rustls/0.23.46/source/src/conn.rs#461
[write_tls]: https://docs.rs/crate/rustls/0.23.46/source/src/conn.rs#812
[the reader]: https://docs.rs/crate/rustls/0.23.46/source/src/conn.rs#182
[rustls errors]: https://docs.rs/crate/rustls/0.23.46/source/src/error.rs#75
[UnbufferedClientConnection]: https://docs.rs/crate/rustls/0.23.46/source/src/conn/unbuffered.rs#18
[AWS-LC provider]: https://docs.rs/crate/rustls/0.23.46/source/src/crypto/aws_lc_rs/mod.rs#32
[embedded-tls 0.19.0 provider]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/config.rs#141
[blocking connection]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/blocking.rs#57
[WebPKI verifier]: https://docs.rs/crate/embedded-tls/0.19.0/source/src/webpki.rs#168
