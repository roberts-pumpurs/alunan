# 0176. Read one file from a WASI 0.2 preopen

Accepted for wasm32-wasip2 with the 0.2.12 command world.

## Question

A component reads `data`. Can the launcher pass two directories and
let the adapter pick one? Does a two-byte read mean the file ended?

```sh
rg -n 'readPreopened|WasiFileRead' tests/library/wasi-file.alu
rg -n 'ALUNAN_WASI_INPUT|uses_preopen' src/adr_0058_tooling_defaults.rs
rg -n 'dirs.len|eof|wasi_drop_file' src/adr_0071_host_environments/wasi_file.c
target/debug/alunan explain --host --target wasm32-wasip2 tests/library/wasi-file.alu
```

The [declaration](../../src/adr_0071_host_environments/wasi_file.alu)
lists the operations. Follow the [launcher](../../src/adr_0058_tooling_defaults.rs)
for the host directory. The guest cannot check that an embedding
mapped the intended directory to the guest path.

## Decision

`std::wasi::readPreopened(name, &mut dest)` needs WasiPreopens,
WasiOpen, WasiFileRead and Stall. The caller receives a byte count
bounded by the destination. The adapter owns the descriptors and
drops them before returning. There is no checked close result.
The [native file contracts](../host/contracts.md) remain unavailable.

A reachable call under `alunan run` requires an absolute host directory
in ALUNAN_WASI_INPUT. Reject `::` in the path because it separates a
host path from a guest path in the runner. Pass one directory as
`/input`. An external launcher must grant exactly that one preopen
and enforce confinement. The guest checks the count and name and drops
all descriptors on mismatch. The path alone cannot establish identity.

The [provider](../../src/adr_0071_host_environments/wasi_file.c)
accepts a single UTF-8 component. Reject an empty name, leading dot,
slash or zero byte. Request read rights without following a final link,
creating or truncating. The [world](../../src/adr_0071_host_environments/wasip2.wit)
selects the [0.2.12 filesystem methods and error codes](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/types.wit)
and [preopen list](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/preopens.wit).
For WASI 0.3, [ADR 0209](0209-wasi-file-stream.md) defines when
the stream and future establish a complete read.

Request at most 4,096 bytes per read. Advance the offset by the actual
count, including short reads. Stop on the EOF flag. When the destination
fills without EOF, request one byte to distinguish an exact fit from
Full. An empty nonterminal response returns NoProgress. Open and Read
carry the original filesystem error discriminant. Ignore the buffer
on error. It may contain a prefix.

The preopen list and its nested guest names share a separate 4,096-byte
area. The embedding must fit that bound. Exceeding it traps during
canonical lowering, before the adapter can inspect or drop the result.
The single `/input` entry needs 18 bytes. No application allocator is
required.

## Evidence

Run `python3 -Bu tests/wasi.py`. Check the two filesystem imports with
wasm-tools, run the component with Wasmtime and reject a foreign guest
name and an escaping symlink. The [adapter fixture](../../tests/wasi-file.mjs)
checks requested offsets, access flags and the exact drop sequence on
short reads, overflow, zero progress, errors and duplicate grants.
