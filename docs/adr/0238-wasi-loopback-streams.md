# 0238. Exchange a fixed reply over WASI 0.3.3 TCP streams

Accepted for wasm32-wasip3. Extends [ADR 0221](0221-wasi-loopback.md).

## Question

Can the example contact port 8080 with a grant for 8081? If the host
delivers five bytes and then reports a reset, does the exchange succeed?

```sh
rg -n 'exchangeLoopback|reply' tests/library/wasi-tcp.alu
target/debug/alunan explain --host --target wasm32-wasip3 tests/library/wasi-tcp.alu
rg -n 'grant_loopback|inherit-network' src/adr_0071_host_environments/wasi.rs
rg -n 'granted_peer|connect_tcp|send_request|receive_reply|receive_result' src/adr_0071_host_environments/wasi_tcp.c
```

Compare the call's port with the launch value. The adapter returns
`Denied` before socket creation on a mismatch. Follow `receive_reply`
through the future read. A reset after five bytes returns `Read(5)`.
The call site alone cannot tell you when the host reports an error.

## One grant on both targets

Keep the [declaration and effects](../../src/adr_0071_host_environments/wasi_tcp.alu)
from 0.2.12. Only a reachable call adds imports or requires the grant.
The [0.3.3 world](../../src/adr_0071_host_environments/wasip3.wit) uses
`wasi:cli/environment` and `wasi:sockets/types`. The host plan still
lists `Network` and `Poll` so programs can use the same signature.
On this target the host supplies network access and drives pending
operations during a blocking call. There is no network handle or pollable.

The launcher accepts only `ALUNAN_WASI_CONNECT=127.0.0.1:port`, with
a decimal port from 1 through 65535 and no leading zeroes. The adapter
requires that single environment entry. It creates an IPv4 socket and
awaits one [connect](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/sockets/wit/types.wit).
Creation errors return `Create(code)`. Connect errors return `Finish(code)`.
The 0.3.3 discriminant for refusal is 9. On 0.2.12 it remains 14.

## Transfer and cleanup

Call `send` once with one stream for the whole request. Offer at most
4,096 bytes per transfer. Advance by the count the host accepts.
Drop the writer to half-close the socket, even for an empty request.
Read and drop the send future. An error returns `Write`. If the future
succeeds but the consumer closed before taking all bytes, return
`WriteClosed`. Never replay a prefix. Success cannot prove peer consumption.

After a successful send, acquire one receive stream and its future.
Count bytes delivered with closure. Stop on closure or when the reply
fills, without probing for EOF. Drop the reader, read the future once
and drop it. A failed future returns `Read(n)` even at capacity.
A successful future with a short reply returns `Eof(n)`. Discard any
unread data. Drop the socket last, including after a failed connect.

Cancellation, a zero count without closure, an excess count or an
unavailable future returns `BindingError`. Cleanup still applies.
A trap ends execution outside this guarantee. The nested environment
and any optional error string each have a 4,096-byte allocation limit.
The exchange has no deadline. The peer must read the request before
it can depend on the caller reading the reply.

## Runtime enforcement

Wasmtime 51.0.0 links the 0.3.3 component against its
[0.3.0 socket declarations](https://github.com/bytecodealliance/wasmtime/blob/v51.0.0/crates/wasi/src/p3/wit/deps/sockets.wit).
With only `-S tcp=y`, the runtime denies the connect. The CLI has no
per-peer grant. The launcher enables `inherit-network` and disables
UDP and name lookup. This gives the component broader TCP authority
than the program requested. The reviewed adapter enforces the peer.
Checking imports cannot constrain the address passed by arbitrary code.

An embedding that runs untrusted components must enforce both
[host checks](https://github.com/bytecodealliance/wasmtime/blob/v51.0.0/crates/wasi/src/sockets/tcp.rs).
Allow the implicit IPv4 bind on `0.0.0.0:0` and restrict the connect to
the granted endpoint. The address does not identify the process that
owns the port.

## Evidence

Run `python3 -Bu tests/wasi.py`. A listener checks for unwanted
connections, reads a 4,097-byte request through FIN and keeps the
connection open after a full reply. The [controlled host](../../tests/wasi-tcp-stream.mjs)
forces short transfers, closure with bytes, late failures and malformed
counts. It checks which handles the compiled adapter releases on each path.
