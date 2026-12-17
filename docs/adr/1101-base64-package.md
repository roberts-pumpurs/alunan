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
rg -n 'core::encoding::|base64' examples/websocket/src/handshake.alu examples/issue-auth/src/lib.alu tests/library/codecs.alu
```

The [handshake](../../examples/websocket/src/handshake.alu) and
[session issuer](../../examples/issue-auth/src/lib.alu) each wrap
`base64` in a local `encode` function. Both require an exact fit.
The handshake and [standalone test](../../tests/library/codecs.alu)
also use SHA-1. Keep that import when migrating them.

This step leaves the old lookup in place until the callers move.
The [inventory](../research/library-inventory.md) still counts 250
declaration paths, 27 child modules, three reserved roots and 59 bare
names. Removing the old Base64 export will leave `core::encoding`
available through `sha1`.
