# 0209. Await the WASI 0.3 file read result

Accepted for wasm32-wasip3 with the 0.3.3 command world.

## Question

If `readPreopened` gets two bytes and the stream closes, can the
program treat those bytes as a complete file? What if it gets no bytes?

```sh
rg -n 'readPreopened|WasiFileError.Read' tests/library/wasi-file-stream.alu
rg -n 'read_bytes|read_contents|file_result' src/adr_0071_host_environments/wasi_file.c
target/debug/alunan explain --host --target wasm32-wasip3 tests/library/wasi-file.alu
```

The host plan shows the grant and the adapter. Both targets use the
same Alunan declaration. To see which result establishes success,
follow the `P3` branch in the [adapter](../../src/adr_0071_host_environments/wasi_file.c)
and the [0.3.3 world](../../src/adr_0071_host_environments/wasip3.wit).

## Decision

Keep the single `/input` grant, name checks, effects and destination
bound from [ADR 0176](0176-wasi-input.md). A reachable file read adds
only `wasi:filesystem/preopens@0.3.3` and `wasi:filesystem/types@0.3.3`.
The [descriptor methods](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/filesystem/wit/types.wit)
provide an async `open-at` and a `read-via-stream` pair. The runtime
drives pending work while the caller waits.

Start at offset zero. Request up to 4,096 bytes at a time. Continue
after short reads and count bytes delivered with stream closure.
Probe one byte when the destination fills before closure, even for
zero capacity. An extra byte means `Full`. A nonterminal transfer of
zero bytes means `NoProgress`.

Drop the stream, read the future once and drop it before releasing
the file and directory. This also applies after overflow or an empty
stream. A filesystem error from the future takes precedence over
the byte count and `Full`. Return `Read(code)` in that case. Otherwise,
a cancelled transfer, invalid count or unavailable future yields
`BindingError`. Ignore the destination on error.

`Open` and `Read` carry the target's error discriminant. For example,
`no-entry` is 19 on 0.3.3 and 20 on 0.2.12. The adapter discards the
optional string in `other`. The string must fit the 4,096-byte scratch
area or canonical lowering traps.

## Evidence

Run `python3 -Bu tests/wasi.py`. Wasmtime reads real files and reports
a directory read failure through an empty stream. The
[controlled host](../../tests/wasi-file-stream.mjs) also fails the
future after partial input and checks handle disposal on every return.
