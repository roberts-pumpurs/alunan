# Compute the WebSocket handshake digest

Add the [package](alunan.toml) to a sibling application's `alunan.toml`.

```toml
[dependencies]
handshake_digest = { path = "../handshake-digest" }
```

Import `use handshake_digest::sha1;`. Run `alunan check` in the
application and commit its updated `alunan.lock`.

Append `258EAFA5-E914-47DA-95CA-C5AB0DC85B11` to the encoded
`Sec-WebSocket-Key` value. Pass those bytes to `sha1(input, &mut dest)`.
The compiler checks that `dest` is exactly 20 bytes long. If the input
length in bits does not fit in a `u64`, `sha1` returns `false`. On success,
Base64-encode the 20 bytes in `dest` to get `Sec-WebSocket-Accept`.

## Verify

Run these commands in this directory.

```sh
alunan test --locked
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) runs the [locked caller](tests/caller/src/main.alu)
in the interpreter and as a native executable. It checks `wasm32-wasip2`
and `wasm32-wasip3` without running them. It checks for host requests
and verifies that wrong buffer sizes, missing imports or packages,
and missing or stale locks fail the build check.
