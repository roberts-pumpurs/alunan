# 0087. Link only the WASI services a command uses

Status: Accepted for the prototype

Scope: [Platform requirements](README.md#platform-requirements)

## Question

Does a command that reads one byte also get access to stdout or the
clock? Who releases the input if the command exits after that byte?

```sh
rg -n 'early|imports' tests/wasi.py
rg -n 'finish_input|finish_wasi|read_stream' src/adr_0071_host_environments/wasi.c
wasm-tools component wit path/to/command
```

Search the Alunan entry for the declared permissions. Follow called
helpers to see which operations use them. Check the component to see
which imports survived linking. A search for Stdin alone misses the
resource drops that the adapter needs.

## Decision

Use separate [0.2.12](../../src/adr_0071_host_environments/wasip2.wit)
and [0.3.3](../../src/adr_0071_host_environments/wasip3.wit) command
worlds. Both expose a single run operation. Exit zero maps to success.
The embedded declarations bound the available imports. The linker
removes unused operations. An empty main imports nothing. The
[profile](../host/wasi.md) excludes sockets, native file grants and arguments.
[ADR 0176](0176-wasi-input.md) adds a WASI-specific input grant on 0.2.12.
The embedding must supply binary streams. A terminal that transcodes
bytes cannot meet this contract.

Before installing a command, the [component check](../../src/adr_0071_host_environments/wasi.rs)
reads the outer imports and exports. It allows the versioned interfaces
for reachable operations and their stream types. It requires the selected
version of `wasi:cli/run` as the sole export. The linker can remove a call
and its import. Nested modules resolve their imports inside the component.
The [provider review](0074-trusted-declarations.md) still covers the code
behind each interface.

The [adapter](../../src/adr_0071_host_environments/wasi.c) allows
one transfer at a time. Cap stream calls at 4096 bytes and entropy
calls at 256. One 4096-byte scratch array holds a returned byte list
until the caller copies it. The adapter has no application allocator.
Only a reachable entropy call or a 0.2 input read needs the list buffer.
Declaring `needs Stdin` alone keeps the same initial memory size as an
empty command.
The 0.2 adapter acquires a stream on first use and drops it on error,
EOF or command return. The 0.3 adapter retains the input stream and
completion future. On early return it drops the read end and waits for
completion. A write starts a consumer, transfers a chunk, drops the
producer and checks the future. Failure retires the stream.
[Standard error](0125-standard-error.md) and standard output have
separate imports and failure state.

The command waits synchronously. Wasmtime must drive pending operations.
For 0.3 the runner enables p3 and component-model-more-async-builtins.
The [stream errors](0119-stream-failures.md) distinguish a broken pipe
from an encoding failure on 0.3. On 0.2 a closed output gives BrokenPipe.
A last-operation-failed result carries an opaque resource. Drop it once.
Host traps end execution outside this interface.

Run `python3 tests/wasi.py` after `cargo build --locked` with the
[weather tools](../../examples/weather/README.md#run-the-cross-target-checks)
and Node.js on PATH. The [clock checks](0118-clock-domains.md) use Node.js
to supply controlled readings. The test inspects the exact imports, exits with unread input,
then checks repeated EOF and binary transfers across chunk boundaries.
Search `check_unexpected_import` in [the test](../../tests/wasi.py) for
the link failure case. It substitutes a valid stdout component while
building a stdin reader. The compiler names the extra interface and
leaves the previous executable in place.
