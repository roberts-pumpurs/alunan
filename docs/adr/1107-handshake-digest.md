# 1107. Package the WebSocket handshake digest

## Why does a 60-byte challenge need two blocks?

```sh
rg -n 'challenge|sha1\(|fn encode' examples/websocket/src/handshake.alu
rg -n 'handshake_digest|dGhl|hash' examples/handshake-digest/tests/caller
rg -n 'fn sha1|remaining|end ==|h.store|fn store' examples/handshake-digest/src/lib.alu
rg -n 'fn encoded|s3pP' examples/base64/tests/caller/src/main.alu
```

The [upgrade](../../examples/websocket/src/handshake.alu) appends the
36 bytes of the WebSocket GUID to the 24 bytes of the encoded key.
The [digest](../../examples/handshake-digest/src/lib.alu) needs one
padding byte and eight bytes for the bit count. Only four bytes remain
in the first block. Follow `remaining < 56` to see why `end` is 128.
The branch at `end == 128` compresses the second block. Then
`Digest.store` writes five four-byte words.

The [locked caller](../../examples/handshake-digest/tests/caller/src/main.alu)
checks the 20 raw bytes for the key `dGhlIHNhbXBsZSBub25jZQ==`.
The [Base64 caller](../../examples/base64/tests/caller/src/main.alu)
checks the resulting header value, `s3pPLMBiTxaQ9kYGzzhZRbK+xOo=`.

## Decision

Ship the existing SHA-1 implementation unchanged as
`handshake_digest::sha1` for WebSocket interoperability. The package
exports only this operation. The caller supplies the input bytes and
the compiler checks that the destination has exactly 20 bytes.
If the bit count cannot fit in a `u64`, the function returns `false`
before writing. It needs no allocator, host grants or other packages.

The upgrade owns key validation, the GUID and Base64 encoding. This
keeps those protocol choices together. A search for `sha1` alone
cannot tell which implementation a caller uses. Follow the import
and the [caller lock](../../examples/handshake-digest/tests/caller/alunan.lock)
to `../..`. The lock records the path and version. Edits to the
source at that path still affect the build.

## Verification

The [package checks](../../examples/handshake-digest/README.md#verify)
run a relocated caller in the interpreter and as a native executable.
The caller covers both sides of the padding boundary at 55 and 56
bytes and again at 119 and 120 bytes. The checker rejects destinations
of 19 and 21 bytes. On arm64 macOS, the caller also ran under Wasmtime
on `wasm32-wasip2` and `wasm32-wasip3`. Neither component imported
a host interface.

In private copies of `3bdd9cd3`, the WebSocket client, named client,
server, relay and Base64 caller kept the same host requests, bindings
and providers after the import changed. The native server returned
the expected accept value for three keys. The client rejected an
accept value for a different key. The [version proof](../../examples/websocket/verify/Version.lean)
still checked after the source offsets changed. Its claim covers
`validVersion` only. The digest checks compare concrete inputs.
