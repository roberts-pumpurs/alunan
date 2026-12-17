# WASI host profiles

Read the [call shapes](wasi-signatures.md) and [contracts](wasi-contracts.md) for all versions. This page limits admission for the first milestone.

Choose a component target at build time. Keep
[0.2.12](https://github.com/WebAssembly/WASI/releases/tag/v0.2.12)
and [0.3.3](https://github.com/WebAssembly/WASI/releases/tag/v0.3.3)
separate. The first uses wasi:io resources. The second uses component
streams and futures. Target wasm32 with a single outstanding call per
stream. The embedding runtime must drive pending work while Alunan waits.

## Reproduce the inventory

For each tag read the top-level WIT files under each proposals package's
wit directory, excluding nested dependency copies. Count functions,
methods, static functions and constructors once at the declaration.
Include optional declarations and record the owning interface and resource.
Resolve availability annotations and world imports separately at link time.
The [inventory](wasi-inventory.md) links each group to its WIT source.
There are 33 files in 0.2.12 and 24 in 0.3.3. Resource destruction
is implicit. Types, world inclusions and canonical ABI helpers add no
explicit WIT functions to those totals.

The historical [snapshot-01 WITX](https://github.com/WebAssembly/WASI/blob/snapshot-01/phases/snapshot/witx/wasi_snapshot_preview1.witx)
list counts literal export declarations. Exclude that whole profile.
It does not cover later Preview 1 extensions. Reject custom imports
until they have a reviewed binding.

## First milestone admission

Export cli/run for the command wrapper. See the [0.2 world](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/command.wit)
and [0.3 world](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/command.wit).
A world describes available interfaces. Inspect the emitted component's
actual imports and the methods reachable through its adapters. Only admit
the following uses and the resource cleanup they require. Importing an
interface can expose more methods than the adapter needs. Keep raw
references private. Exclude all remaining declarations including HTTP,
other socket and environment calls, timezone, insecure random, exit and terminal control.
Use a minimal world when the larger world would require unrelated grants.

| Contract | 0.2.12 | 0.3.3 |
| --- | --- | --- |
| Stdin | cli/stdin.get-stdin once, input-stream.blocking-read | cli/stdin.read-via-stream once, retain the stream and future |
| Stdout | cli/stdout.get-stdout once, output-stream.blocking-write-and-flush | cli/stdout.write-via-stream per chunk, await its result |
| [Stderr](../adr/0125-standard-error.md) | cli/stderr.get-stderr once, output-stream.blocking-write-and-flush | cli/stderr.write-via-stream per chunk, await its result |
| MonoNow | clocks/monotonic-clock.now | clocks/monotonic-clock.now |
| WallNow | clocks/wall-clock.now, checked unsigned seconds | clocks/system-clock.now, signed seconds |
| Entropy | random/random.get-random-bytes, exact length | random/random.get-random-bytes, accumulate short reads |
| readPreopened | get-directories, open-at, read with EOF flag | get-directories, async open-at, read-via-stream and terminal future |
| [exchangeLoopback](../adr/0221-wasi-loopback.md) | get-environment for one peer grant, instance-network, create-tcp-socket, start-connect, finish-connect, subscribe, block, blocking-write-and-flush and blocking-read | [One peer grant](../adr/0238-wasi-loopback-streams.md) via get-environment, tcp-socket.create, connect, send and receive |
| Native scoped files | Unsupported in the stock profile | Unsupported in the stock profile |

Reserve bounded adapter storage when instantiating the component.
Account for canonical ABI list storage and pending futures. Release each
temporary after copying or completion. If lowering requires an Alunan
allocator, expose Alloc and Free on that binding and propagate them.
Reject an adapter that silently acquires an application allocator.
A missing required import fails linking. Treat a host trap as a failed
execution outside ordinary Result handling. No automatic replay.

## Where the TCP grant applies

`alunan run` uses the Wasmtime CLI. The generated adapter checks
`ALUNAN_WASI_CONNECT` before connecting. The CLI gives the component
broader TCP access.

To enforce the destination in the runtime, launch the built component
with the [optional host](../../hosts/wasi-loopback/README.md). It checks
each connect against the granted `127.0.0.1:port` on both profiles.
It allows the implicit local bind needed for connect and rejects
[explicit bind imports](../adr/0282-wasi-loopback-host.md#decision).
The grant identifies a port. A different process can claim it after
the listener exits.

## Stream protocol

Require byte-preserving streams. The [0.2 stream interface](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/streams.wit)
permits text transcoding. Refuse a byte grant when the embedding cannot
promise binary transport. For positive input sizes map closed to EOF
and last-operation-failed to Io. Drop the error resource. An empty
successful blocking read violates the progress contract. A nonblocking
empty list would mean temporarily unavailable. Bound each blocking
write and flush to the specified 4096 bytes. Map closed on output to
Closed. Preserve uncertainty about progress on failure.

For [0.3 stdio](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/stdio.wit)
copy at most the requested input prefix. Leave excess bytes in the
stream. Return buffered bytes before reporting the terminal result.
At end of stream await the future. Only success produces EOF. Record
the terminal state for later reads. On early exit drop the read end
and settle the future. For output start the consumer, feed one bounded
chunk while driving the consumer, close the producer, then await the
future before returning success. A dropped reader requires checking
the result. Map pipe to BrokenPipe and illegal-byte-sequence to Encoding.
Retire failed streams. Do not retry the last chunk.

For [0.3 random](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/random/wit/random.wit)
each positive request must return at least one byte. Reject zero or
excess counts. The [0.2 operation](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/random/wit/random.wit)
requires the requested length. Skip empty requests on both targets.

## Filesystem access

`readPreopened` reads one file under a launcher-selected directory on
[0.2.12](../adr/0176-wasi-input.md) and [0.3.3](../adr/0209-wasi-file-stream.md).
It requires WasiPreopens, WasiOpen, WasiFileRead and Stall.

### Why decline native file grants?

Both [0.2 descriptors](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/types.wit)
and [0.3 descriptors](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/filesystem/wit/types.wit)
support directory-relative lookup. Neither signature proves the absence
of intermediate symlinks or mount crossings. Paths use strings. Unix
path bytes can be invalid UTF-8. Resource drop has no close error result.
An append stream also lacks the native per-write count on failure.
Do not translate drop to a successful checked close, replace invalid
bytes or grant a directory by matching its displayed preopen name.

The [WASI file contract](wasi-contracts.md#filesystem) can borrow a host-supplied descriptor, use
descriptor.read with an explicit offset on 0.2 or read-via-stream on
0.3, and leave ownership with the host. Test milestone refusal even if a preopen exists.

Run [the common cases](verification.md) twice. On 0.2 split 4097 bytes
into 4096 and 1. Fail the second flush. On 0.3 deliver bytes followed
by a failed future and check the next read. Exercise both orders of
producer and consumer completion. Require zero live adapter resources
after normal exit and handled failures.
