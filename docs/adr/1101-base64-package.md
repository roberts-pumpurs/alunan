# 1101. Ship Base64 as a core-only package

## Why does the caller see `Zm9v!` after an error?

```sh
rg -n 'base64|EncodeError|nonceLen|Zm9v!' examples/base64/{tests/caller,src}
rg -n 'fn digit|EncodeError.Full|dest.len|dest\[out' examples/base64/src/lib.alu
```

The [caller](../../examples/base64/tests/caller/src/main.alu) imports
`base64` as `encode`. Follow its [lock](../../examples/base64/tests/caller/alunan.lock)
two directories up to [the library](../../examples/base64/src/lib.alu).
The loop checks for four free bytes before it writes each group.
It encodes `foo` as `Zm9v`. The last byte of the five-byte buffer
cannot hold the four bytes for `x`, so the function returns
`Err(EncodeError.Full)` and leaves the final `!` untouched.
Follow `digit` for the alphabet and the last two writes for padding.

## Decision

Ship the encoder and its private helper as ordinary Alunan source under
[the package rules](0068-packages.md). Define `Full` in the package's
`EncodeError` enum. Using the bare [compiler error](../../src/adr_0009_recoverable_errors.rs)
would keep a dependency on its constructor even after moving the loop.

Keep the successful length bound `n <= dest.len()`. It lets the caller
slice the output at `nonceLen` without a second check. The caller owns
both buffers. Encoding needs no allocation or host service. A caller
that needs all-or-nothing publication must wait for success before
it exposes the bytes.

## Consequences

The [verifier](../../examples/base64/verify.py) relocates both packages
and checks the caller with its own lock. The lock records the dependency
path and version. Edits to the source at that path still take effect.
Removing the library manifest breaks resolution even with the lock present.

The [resolver](../../src/adr_0067_modules/lookup.rs) reports
`cyclic import base64` for `use base64::base64;`. A reader searching
for `base64(` can miss calls through the test's alias. In applications
that already call `base64`, [alias the dependency](../../examples/base64/README.md)
and import `base64_codec::base64` to keep those calls searchable.

```sh
rg -n 'handshake_digest|base64' examples/websocket/src/handshake.alu examples/issue-auth/src/lib.alu examples/base64/tests/caller/src/main.alu
```

The [handshake](../../examples/websocket/src/handshake.alu) and
[session issuer](../../examples/issue-auth/src/lib.alu) each wrap
`base64` in a local `encode` function. Both require an exact fit.
The [digest caller](../../examples/handshake-digest/tests/caller/src/main.alu) checks the raw
SHA-1 bytes, including boundary lengths around the last block.
The [package caller](../../examples/base64/tests/caller/src/main.alu)
checks the same hashes after encoding, including the upgrade challenge.

The client, named client, server, relay, session caller and issue
tracker retained the same host requests, bindings and provider identities.
The old locks failed for both direct packages and the relay, session
caller and tracker. Refresh each in its own directory with `alunan check`.
The WebSocket proof fixtures now [copy the dependency](../../tests/websocket_fixture.py)
to preserve the relative path when testing private edits.

After the caller migration, removing the built-in encoder reduced
public declaration paths from 250 to 249. The [inventory](../research/library-inventory.md)
then counted 27 child modules, three reserved roots and 59 bare names.
[Moving the digest](1107-handshake-digest.md) later removed the last
`core::encoding` export. The [lookup check](../../scripts/library-inventory/lookup.py)
requires the old Base64 import to fail and checks every remaining path.
