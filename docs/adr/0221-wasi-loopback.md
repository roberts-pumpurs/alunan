# 0221. Read a fixed-size reply from one WASI TCP peer

Accepted for wasm32-wasip2 with the 0.2.12 command world.

## Question

Can a program that asks for port 8080 connect when the launcher grants
port 8081? If the peer sends two of five bytes, what does the caller see?

```sh
rg -n 'exchangeLoopback|reply' tests/library/wasi-tcp.alu
target/debug/alunan explain --host --target wasm32-wasip2 tests/library/wasi-tcp.alu
rg -n 'grant_loopback|inherit-network' src/adr_0071_host_environments/wasi.rs
rg -n 'granted_peer|start_connect|WasiTcpError_Eof' src/adr_0071_host_environments/wasi_tcp.c
```

The host plan names the launch variable and the adapter. Follow the
port argument through the caller and compare it with the launch value.
Source alone cannot tell you which process owns a port at launch.

## Decision

`std::wasi::exchangeLoopback(port, request, &mut reply)` makes one
connection to `127.0.0.1`. The [declaration](../../src/adr_0071_host_environments/wasi_tcp.alu)
requires Environment, Network, TcpCreate, TcpConnect, Poll, TcpSend,
TcpReceive and Stall. The compiler rejects direct calls to these
operations. The caller cannot keep a socket or use it for another peer.
The [0.2.12 world](../../src/adr_0071_host_environments/wasip2.wit)
already provides blocking byte streams. The 0.3.3 target would need a
different send and receive protocol and rejects this call.

Only a reachable call adds imports or requires a launch grant.
`alunan run` requires `ALUNAN_WASI_CONNECT=127.0.0.1:8080` for the
example. The port must be decimal, between 1 and 65535, without leading
zeroes. The launcher passes just that variable to the guest. The
[adapter](../../src/adr_0071_host_environments/wasi_tcp.c) requires
exactly one entry and compares the endpoint before socket creation.
With a grant for 8081, the call to port 8080 returns `Denied` before any
network call. The grant permits the system to choose the local address
and ephemeral port.

## Embedding assumptions

The Wasmtime 51 CLI has no per-peer filter. The launcher enables
`inherit-network` for this binding and disables UDP and name lookup.
The reviewed adapter enforces the peer restriction. The launcher trusts
the compiler, component tools and generated component. Its import check
limits interfaces and cannot prove which address arbitrary code will
pass to `start-connect`. An embedding that accepts untrusted components
must enforce the peer and implicit bind at the host socket boundary.
The embedding must supply a stable environment that fits the 4,096-byte
area for nested lists. Oversized lists trap during canonical lowering.

## Progress and cleanup

Start once. If finish reports `would-block`, subscribe, block, drop
the pollable and retry finish. `Create`, `Start` and `Finish` carry the
WASI error code. Connection refusal has code 14.

Write and flush up to 4,096 bytes per call. A failed write may have sent
a prefix. Return `WriteClosed` or `Write` without replay. Success says
nothing about peer consumption. Read up to 4,096 bytes at a time until
the reply buffer fills. Continue after a positive short read.
`Eof(n)` and `Read(n)` report how many bytes preceded closure or failure.
If the peer closes after two bytes, the caller gets `Eof(2)`.
An empty successful blocking read or excess count yields `BindingError`.
A full buffer succeeds without probing for more data.

Drop the network after start, error handles on failure and both streams
before the socket on every return. A trap ends execution outside this
guarantee. There is no deadline, half-close or concurrent transfer.
Use a peer that reads the request without waiting for EOF and sends a
reply of known length.

## Evidence

Run `python3 -Bu tests/wasi.py`. Wasmtime exchanges 4,097 request bytes
and five reply bytes on loopback. A listening socket observes no connection
for denied peers. The [controlled host](../../tests/wasi-tcp.mjs) forces
two pending finishes, splits the reply and checks the drop order after
success and failure.
