# Alunan WASI operation contracts

Look up each permission in the [registry](registry.md).
Use the [declaration inventory](wasi-inventory.md) to find the pinned WIT
for each package, interface and resource. The [signature index](wasi-signatures.md)
gives parameter and result types. Here 0.2 means 0.2.12 and 0.3
means 0.3.3. A rule applies to both unless it names a version. The last
section covers the separate snapshot-01 ABI.

These are binding requirements. The [shared operations](contracts.md#operation-list)
define the first milestone. The [stock profile](wasi.md) determines which
of those a target must support in that milestone. The other effect names below are
proposals. Specifying an operation neither installs a binding nor grants
access. For example, search for `HttpSend` to find possible client calls,
then follow the client grant to its configured destinations. Reading or
editing a request alone cannot send it.

## Rules for every entry

* Check the selected version, world, import or export direction and
  feature gates during check, build and run. Reject unavailable bindings
  before execution. Inspect reachable adapter calls even if an interface
  imports more names. Keep raw imports and resource indices private.
  Type declarations such as 0.3 cli/types and clocks/types add no calls.
* Require each named effect in the caller and every forwarding helper.
  Require the matching launcher service for a singleton. For objects,
  parameterize every effect by the exact nominal scope S of its grant,
  written once here as `Effect<S>`. For two objects require both scopes.
  A derived handle retains its parent's restrictions. Reject a missing
  grant or a wrong mode before dispatch. A host must enforce policy at
  the actual operation when a target can change after validation.
* An export receives invocation authority from the embedding. Its effect
  names the wrapper's service. Check the user callback's full effects
  separately. A value received in a callback confers no authority over
  another invocation.
* Unless specified otherwise, a call borrows its receiver until return,
  takes an exclusive borrow for mutation or progress, and returns a value
  or a fresh owner. Move owned WIT arguments on dispatch even on error.
  Keep async borrows until completion or confirmed cancellation. Serialize
  operations per stream end. Copy or transfer buffers before releasing a
  caller's borrow. Bound lists, products, offsets and canonical ABI storage
  on wasm32. Charge application allocation to `Alloc` and `Free` if needed.
* Every resource in the inventory has an implicit drop. Require
  `WasiDrop<S>` for explicit disposal of an owned handle. Bindings include
  cleanup of private temporaries in their named effects. Consume each
  owner once. Drop subscriptions before their sources and child resources
  before parent destruction or transfer. Release independent owners even
  after an earlier failure. Drop has no checked result. It cannot implement
  `FsClose`, flush, finish a message or attest to delivery.
* Plain functions complete during the call, possibly after host work.
  Async functions can suspend. Drive the embedding while waiting. For
  input with a completion future, return buffered items first, then await
  the result on closure. Cache EOF only on success. Report the terminal
  error after the last item. For output, start the consumer before feeding
  a bounded producer. Drive both, close the producer, then check completion
  even if the reader quit early. On cancellation close owned ends, settle
  or cancel outstanding work and release handles. Never infer rollback.
* Preserve the originating interface, operation, declared error variant
  and payload through the adapter. Keep unit errors distinct by operation.
  Preserve absence, pending, EOF and zero progress separately. The
  milestone maps these outcomes to its [failure families](contracts.md).
  Infallible WIT has no recoverable host error channel. Reject invalid
  counts, invalid time fields and malformed replies as host contract
  violations. Treat traps as failed executions. Never replay a mutation
  or assume a failed write transferred zero bytes.

For conformance, trace dispatches, transfers, progress and drops against
each pinned interface. For every declaration test a valid call, missing effect,
wrong grant and each declared failure path the binding handles. For each
owner test reuse after transfer and cleanup on early return. Require zero
outstanding adapter owners after settlement. For each stream test delayed
completion, early cancellation and failure after a prefix. Exercise both
orders of producer and consumer progress. The cases below add specific
observations to the [common checks](verification.md).

## Commands and standard handles

| Declaration | Effect and authority | Result and lifetime |
| --- | --- | --- |
| cli/run.run | `CommandRun` on the exported command invocation | Invoke the entry point once per call. Return success or unit failure after cleanup. The 0.3 export is async. |
| environment.get-arguments | `Arguments` on the supplied argument list | Copy ordered strings, including empty arguments. |
| environment.get-environment | `Environment` on the supplied environment | Copy name and value pairs. Preserve order and duplicates. Expose a stable launch view. |
| environment.initial-cwd in 0.2, get-initial-cwd in 0.3 | `InitialCwd` on the launch directory hint | Preserve an absent string. A displayed path grants no lookup rights. |
| exit.exit, exit-with-code | `ProcessExit` on the linked instance group | Terminate with success or failure, or the specified unsigned byte code. No return or promise of guest cleanup. Reject a returning import. |
| stdin.get-stdin, stdout.get-stdout, stderr.get-stderr in 0.2 | `Stdin`, `Stdout`, `Stderr` on the corresponding channel | Acquire one owned input or output stream per channel. Serialize access. Use the stream rules below. |
| stdin.read-via-stream in 0.3 | `Stdin` on the input channel | Keep one byte stream and result future. Copy only the requested prefix. Dropping the reader resolves successfully even if bytes remain. Record early disposal separately. |
| stdout.write-via-stream, stderr.write-via-stream in 0.3 | `Stdout`, `Stderr` respectively | Pass a byte stream per bounded chunk. Await the result before reporting the full count. Retire a failed transfer. |
| terminal-stdin.get-terminal-stdin, terminal-stdout.get-terminal-stdout, terminal-stderr.get-terminal-stderr | `TerminalInfo` scoped to the named channel | Return none or an owned terminal-input or terminal-output marker. Both resources support only drop. No read, write or terminal control follows. |

Require binary transport for byte grants. Skip empty application transfers.
On 0.2 use blocking reads and blocking writes with flush. Map input closure
to EOF, output closure to Closed and last-operation-failed to Io. On 0.3
map io, pipe and illegal-byte-sequence to Io, BrokenPipe and Encoding.
Test a missing terminal, different stdout and stderr destinations, and a
4097-byte 0.2 write whose second flush fails. Verify that exit bypasses
normal return and a failed run reaches the launcher.

## Clocks and randomness

| Declaration | Effect and authority | Result and limits |
| --- | --- | --- |
| monotonic-clock.now | `MonoNow` on the instance clock | Return a nondecreasing nanosecond mark. Compare only within that clock domain. Equal samples are legal. |
| wall-clock.now in 0.2, system-clock.now in 0.3 | `WallNow` on civil time | Return Unix seconds and a fraction below one billion nanoseconds. Check unsigned 0.2 seconds before narrowing. Preserve signed 0.3 seconds and backward jumps. |
| monotonic-clock.resolution, wall-clock.resolution in 0.2, monotonic-clock.get-resolution, system-clock.get-resolution in 0.3 | `ClockResolution` scoped to the clock | Return precision. Convert the 0.2 wall seconds and fraction with checked arithmetic. The other durations use nanoseconds. |
| monotonic-clock.subscribe-instant, subscribe-duration in 0.2 | `Timer` on the monotonic service | Own a pollable for an absolute mark or a relative delay. Drop when done or cancelled. |
| monotonic-clock.wait-until, wait-for in 0.3 | `Timer` on the monotonic service | Await the absolute mark or relative duration. A past deadline needs no further tick. |
| timezone.display, utc-offset in 0.2 | `TimeZone` on the configured zone | At the supplied datetime return name, daylight flag and offset in seconds, or just the offset. Unknown zones fall back to UTC, false and zero. |
| timezone.iana-id, utc-offset, to-debug-string in 0.3 | `TimeZone` on the configured zone | Return an optional IANA name, optional signed offset in nanoseconds at the instant, or human diagnostics. Preserve absence. Offset magnitude stays below one day. Never parse diagnostics. |
| random.get-random-bytes, get-random-u64 | `Entropy` on the secure source | Fill bytes or return a secure word. Limit each milestone fill to 256 bytes. Never substitute a seed or insecure source. |
| insecure.get-insecure-random-bytes, get-insecure-random-u64 | `InsecureRandom` on the insecure source | Return bytes or a word with no secrecy or uniqueness guarantee. |
| insecure-seed.insecure-seed in 0.2, get-insecure-seed in 0.3 | `HashSeed` on the initialization service | Read two words once per instance for hash initialization. Deterministic values are legal. |

Gate timezone on `clocks-timezone`. For both random byte interfaces require
exact length in 0.2. In 0.3 accumulate short reads for a fill. Require
one through the remaining count for each positive request. Skip zero.
Test a zero delay, an already elapsed mark, a pre-epoch instant, offset
changes across a clock transition, short random reads and a host that
returns no progress. Verify no insecure call occurs during a secure fill.

## I/O resources in 0.2

An input inherits its source effect, one of `Stdin`, `WasiFileRead`,
`TcpReceive` or `HttpBodyRead`. An output inherits `Stdout`, `Stderr`,
`WasiFileWrite`, `WasiFileAppend`, `TcpSend` or `HttpBodyWrite`.
Use the same effect for every operation in that direction, including
subscriptions. These are private adapter steps when a wrapper already
declares the corresponding service. A standalone readiness query needs
`Poll` on each supplied subscription.

| Declaration | Progress and failure |
| --- | --- |
| error.to-debug-string | `IoDiagnostic` borrows an error for human text. Never branch on the text or log it without a separate output grant. |
| filesystem-error-code, network-error-code, http-error-code | `IoClassify` borrows an error for the corresponding optional typed code. Gate the network operation on `network-error-code`. Keep the original failure if classification returns none. |
| pollable.ready, block, poll.poll | `Poll` tests immediately, waits for one, or waits for any in a borrowed nonempty list. Bound list length to u32. Return ready indices into that list. Errors also wake waiters. Recheck the underlying operation. |
| input-stream.read, skip | Return up to the requested bytes or discarded count. Zero on a positive request means no progress yet. |
| input-stream.blocking-read, blocking-skip | For a positive length wait for progress or stream error. Reject empty success. |
| input-stream.subscribe, output-stream.subscribe | Return a child pollable for read or write readiness, including closure and failure. |
| output-stream.check-write, write, write-zeroes | Obtain a byte permit for the next write. Wait on zero. Supply at most that many bytes or zeroes once, then obtain a new permit. Prevent a permit violation before it can trap. |
| output-stream.flush, blocking-flush | Request a drain. During a pending flush check-write yields zero until completion or error. The blocking form waits for the result. |
| output-stream.blocking-write-and-flush, blocking-write-zeroes-and-flush | Limit a call to 4096 bytes or zeroes. Wait for write and drain. A later error can follow accepted bytes. |
| output-stream.splice, blocking-splice | Require both endpoint effects. Borrow both exclusively. Transfer up to the request and available permit. Return the actual count. The blocking form waits for both ends. Preserve a possible consumed prefix on output error. |

For every stream operation with a stream-error result distinguish closed
from last-operation-failed. Classify and drop the latter's error owner.
Test an empty nonblocking read followed by data, a zero permit during
flush, a failing ready stream, a partial splice and a poll list with the
same source at multiple indices. In 0.3 use component streams, futures
and async waits. No wasi:io resource or permit import exists there.

## Filesystem

These effects require a host-selected descriptor or preopen grant.
[readPreopened](../adr/0176-wasi-input.md) implements a bounded read
of a single component under one granted directory on 0.2.12 and
[0.3.3](../adr/0209-wasi-file-stream.md).
They expose WASI's own guarantees. Neither version supplies all the
proofs for `FsOpenRead`, `FsOpenAppend`, `FsRead`, `FsAppend`, `FsSync`
and `FsClose` as a complete file API. Keep the milestone refusal even
when a preopen has the requested name.

Borrow a directory for each relative path. Preserve the exact Unicode
string. Reject unrepresentable bytes. Require host confinement during
each resolution step, including traversal through links. Reject rooted
paths and escapes with not-permitted. Apply symlink-follow only where
the signature accepts path flags. Do not promise to exclude intermediate
links or mount crossings. Require mutate-directory for mutations and
for opens requesting write, mutate-directory, creation or truncation.
Keep read-only distinct from access denial.

Except for stream construction, 0.3 descriptor methods are async.
In 0.2 each call returns directly. Preserve filesystem error-code,
including missing entries, wrong type, link loops, conflicts, invalid
offsets, capacity limits and I/O faults. In 0.2 distinguish acquisition
failure from a later stream error. In 0.3 inspect the terminal future
even for an empty stream.

| Declaration | Effect and authority | Observable behavior |
| --- | --- | --- |
| preopens.get-directories | `WasiPreopens` on the launcher list | Return owned directory descriptors paired with guest names. Bind identity through the launcher. Drop unused entries. |
| descriptor.open-at | `WasiOpen` on the base, plus `WasiDirectoryWrite` for mutating flags | Honor directory, create, exclusive and truncate flags. Return one owner limited to authorized modes. Preserve an existing-entry failure for exclusive creation. |
| get-flags, get-type, stat, stat-at | `WasiStat` on the object or base | Return effective flags, object type or metadata by handle or lookup. Preserve absent timestamps. A lookup does not pin the target for a later operation. |
| is-same-object | `WasiIdentity` on both live descriptors | Compare object identity, including through hard links. Return a boolean even if contents changed. |
| metadata-hash, metadata-hash-at | `WasiStat` on object or base | Return both halves of a metadata change hint. A collision cannot establish identity or content equality. |
| advise | `WasiAdvise` on the open file | Pass a checked range and access pattern. Success permits the host to ignore the hint. |
| set-size | `WasiResize` on a writable file | Truncate or extend to the requested size. Extension reads as zeroes. |
| set-times, set-times-at | `WasiSetTimes` on object or authorized directory entry | Select unchanged, host now or explicit time independently for access and modification. Preserve precision limits. |
| sync-data, sync | `WasiSync` on the descriptor | Wait for data integrity or full file integrity respectively. Propagate deferred errors. Preserve WIT's permitted no-op cases. |
| read in 0.2 | `WasiFileRead` on a readable file | Read at the explicit offset. Return a bounded prefix and independent EOF bit. Use the EOF bit even on a short read. |
| write in 0.2 | `WasiFileWrite` on a writable file | Write at the explicit offset. Return the actual count. Advance a caller offset only by that count. Stop on zero progress. |
| read-via-stream | `WasiFileRead` on a readable file | Start an independent reader at the given offset. Use an owned input-stream in 0.2 or bytes and a future in 0.3. |
| write-via-stream, append-via-stream | `WasiFileWrite`, `WasiFileAppend` respectively on a writable file | Start at the supplied offset or append at end on each underlying append. A gap before a positioned write reads as zeroes. Acquire an output-stream in 0.2. Supply bytes and await completion in 0.3. Neither guarantees one atomic application chunk. |
| read-directory, directory-entry-stream.read-directory-entry in 0.2 | `WasiList` on a directory and its iterator | Open an independent cursor at the beginning. Read one entry per call until none or failure. Drop the cursor. |
| read-directory in 0.3 | `WasiList` on a directory | Drain a fresh entry stream and await completion. Both versions omit dot and dot-dot. Neither promises a snapshot under mutation. |
| create-directory-at, remove-directory-at, unlink-file-at | `WasiDirectoryWrite` on the containing directory | Create one directory, remove an empty directory or remove a non-directory entry. Preserve not-empty and type failures. Unlinking a link leaves its target intact. |
| readlink-at | `WasiReadLink` on the base | Read link text without following the last link. Reject a rooted target. |
| symlink-at | `WasiSymlink` on the destination directory | Store the supplied relative text at the new path. Reject an absolute target. Creating the link grants no access through it. |
| link-at | `WasiLink` on the source and `WasiDirectoryWrite` on the destination | Apply source lookup flags. Create a hard link without replacing an existing entry. Preserve cross-device failure. |
| rename-at | `WasiRename` on both mutable directories | Move the source entry with the host's replacement rules. Preserve type, nonempty destination and cross-device errors. Never emulate by copy and delete. |

Test a link escape, a read-only base with truncate, a cross-scope rename,
two cursors at the first entry, short data with EOF, a failed directory
future after one entry and two names for the same object. Verify that
failed sync survives disposal. See the I/O section for filesystem-error-code.

## Sockets and name lookup

Scope each effect to a network policy and the relevant socket, resolver
or stream. Check address family, local interfaces, ports and remote peer
at the operation that chooses them. Include wildcard and implicit binds
in that check. Reject a grant if the host cannot enforce its scope.
A resolver answer grants no connect or send rights. Preserve the socket
error-code, including access-denied, invalid-state, invalid-argument,
address-in-use, address-not-bindable, remote-unreachable, connection
failures, timeout, resource limits and unsupported options.

| Declaration | Effect and authority | Progress and result |
| --- | --- | --- |
| instance-network.instance-network in 0.2 | `Network` on the instance service | Own a network resource. Lend it to lookup, bind and TCP connection initiation as required. In 0.3 the embedding enforces network policy without this handle. |
| ip-name-lookup.resolve-addresses in 0.2, resolve-address-stream.resolve-next-address, subscribe | `Resolve` on the network and derived cursor | Start lookup, take one address at a time, wait on a child pollable for would-block and stop at none. Drop the cursor even after a late failure. |
| ip-name-lookup.resolve-addresses in 0.3 | `Resolve` on the resolver | Await a nonempty list in connection preference order. Both versions preserve unresolvable, temporary and permanent failures and exclude IPv4-mapped IPv6 results. |
| create-tcp-socket, create-udp-socket in 0.2, tcp-socket.create, udp-socket.create in 0.3 | `TcpCreate`, `UdpCreate` on the respective factories | Return a fresh unbound socket of the requested family. Creation grants no peer access. |
| tcp-socket and udp-socket start-bind, finish-bind in 0.2, bind in 0.3 | `SocketBind` on an unbound socket and allowed local endpoint | Bind once successfully. Zero port requests host selection. Retry a failed bind only after completion. Query the actual address. |
| tcp-socket.subscribe, udp-socket.subscribe in 0.2 | `Poll` on the socket | Return a pollable for socket progress. Poll the data streams separately. |

In 0.2 each successful start leaves one pending operation. Call its
matching finish even on immediate readiness. On would-block wait and
repeat finish. Never repeat start to poll. Preserve not-in-progress
and concurrency errors. A failed start schedules no finish. In 0.3
bind returns directly and connect differs by protocol.

### TCP

`exchangeLoopback` accepts one granted IPv4 loopback endpoint on
[0.2.12](../adr/0221-wasi-loopback.md) and [0.3.3](../adr/0238-wasi-loopback-streams.md).
The adapter opens the connection, writes the request and reads a fixed-size
reply. On 0.3.3 it half-closes the sending direction and checks both
completion futures. It owns all handles. See [where the TCP grant applies](wasi.md#where-the-tcp-grant-applies)
when choosing a launcher. The remaining TCP operations are proposals.

| Declaration | Effect and authority | Progress and result |
| --- | --- | --- |
| start-connect, finish-connect in 0.2 | `TcpConnect` on a fresh or bound socket and permitted peer | Allow an authorized implicit bind. On completion own the input and output streams. A failed connection attempt leaves only disposal. |
| connect in 0.3 | `TcpConnect` with the same authority | Await one attempt. On success use send and receive separately. Drop a socket after failed connection. |
| start-listen, finish-listen in 0.2 | `TcpListen` on an explicitly bound socket | Complete the transition to listening before accepting. |
| accept in 0.2 | `TcpAccept` on a listener | On would-block wait on the listener. Success yields a connected socket and both streams. Check peer policy before handing them out. |
| listen in 0.3 | `TcpListen` on the socket and `TcpAccept` for the resulting stream | Call once. Permit an authorized implicit bind. Take ownership of each accepted socket. A nonfatal accept failure can be skipped or surface as a closed socket. Stream closure ends acceptance without a separate result future. |
| shutdown in 0.2 | `TcpShutdown` on a connection | Shut down receive, send or both. Receive discards unread data. Send ends further output. Retain the socket owner. |
| send in 0.3 | `TcpSend` on a connection | Supply one byte stream for the entire sending direction. End it to half-close. Await the result. Success cannot prove peer consumption. |
| receive in 0.3 | `TcpReceive` on a connection | Acquire one stream and future. Distinguish graceful peer closure from reset. Dropping the reader discards queued input. Repeated acquisition yields a closed stream and invalid-state. |

In 0.2 use `TcpReceive` and `TcpSend` on the I/O streams acquired by
connect or accept. In 0.3 the data streams can outlive the socket handle.
Track them independently. Closing the last handle releases the OS socket.
Test a refused connect, pending finish twice, accept followed by immediate
reset, concurrent send and receive, a second send and peer EOF while
output remains open.

### UDP

| Declaration | Effect and authority | Progress and result |
| --- | --- | --- |
| udp-socket.%stream in 0.2 | `UdpAssociate` on a bound socket | Select an optional peer. Own one incoming and one outgoing datagram stream. Drop both and their pollables before replacing them. |
| incoming-datagram-stream.receive, subscribe in 0.2 | `UdpReceive` on the input stream | Return up to the requested number of packets with sources. An empty list means no packet. Wait on the input pollable for more. |
| outgoing-datagram-stream.check-send, send, subscribe in 0.2 | `UdpSend` on the output stream and permitted destinations | Obtain a packet count for one batch. Never exceed it. Return the accepted prefix count. On zero capacity wait on the output pollable. Recheck capacity before another batch. |
| udp-socket.connect, disconnect in 0.3 | `UdpAssociate` on the socket and selected peer | Set or change the default peer and receive filter, or remove the association. Connect can implicitly bind. Disconnect without a peer fails with invalid-state. No handshake proves reachability. |
| udp-socket.send in 0.3 | `UdpSend` on the socket and destination | Await a single packet. Permit authorized implicit bind. Reject more than 65536 bytes before dispatch. Smaller packets can still fail with datagram-too-large. |
| udp-socket.receive in 0.3 | `UdpReceive` on a bound socket | Await one whole packet and source. Reject an unbound socket. |

An associated sender may omit the destination or supply the same peer.
Otherwise require a concrete address and nonzero port. Preserve packet
boundaries. Test an empty packet, a mismatched peer, a two-packet permit
with one accepted, replacement of live streams and an oversized packet.

### Address and option methods

For every row borrow the named socket. Use `SocketInspect` for queries
and `SocketConfigure` for setters. These calls return directly. Preserve
invalid-state for unavailable endpoints and option failures where WIT
returns a result. Read back effective values when the host can round or
clamp a request. Never treat a successful setter as an exact reservation.

| Socket | 0.2 query | 0.3 query | Setter in both and meaning |
| --- | --- | --- | --- |
| Both | local-address, remote-address | get-local-address, get-remote-address | Read the bound endpoint or associated peer. Neither has a setter. |
| Both | address-family | get-address-family | Read the fixed family. |
| TCP | is-listening | get-is-listening | Test listener state. |
| TCP | None | None | set-listen-backlog-size requests a queue limit before or during listening. |
| TCP | keep-alive-enabled | get-keep-alive-enabled | set-keep-alive-enabled toggles probes. |
| TCP | keep-alive-idle-time | get-keep-alive-idle-time | set-keep-alive-idle-time sets the delay to the first probe. |
| TCP | keep-alive-interval | get-keep-alive-interval | set-keep-alive-interval sets time between probes. |
| TCP | keep-alive-count | get-keep-alive-count | set-keep-alive-count sets the unanswered probe limit. |
| TCP | hop-limit | get-hop-limit | set-hop-limit requests a positive hop count. |
| UDP | unicast-hop-limit | get-unicast-hop-limit | set-unicast-hop-limit applies to unicast packets. |
| Both | receive-buffer-size, send-buffer-size | get-receive-buffer-size, get-send-buffer-size | set-receive-buffer-size and set-send-buffer-size request byte capacities independently. |

Test an unbound address query, zero hop limit, a rounded buffer size and
an unsupported keep-alive setting. See I/O for network-error-code.

## HTTP

Grant a message factory, a specific exchange, an upstream handler or a
client separately. Keep every derived body, field list, option and
future within its originating scope. A client grant names the permitted
route, methods and destinations. Check the effective scheme, authority,
port, path and headers together at dispatch. Require authority for
HTTP and HTTPS. Enforce destination policy after resolution and on
every redirect the host follows. A handler can route to another component
without network access.

Preserve HTTP error-code variants and their optional payloads through
dispatch, transfer and completion. Distinguish DNS, prohibited destination,
connection, TLS, timeout, policy, protocol, length, size and internal
failures. An HTTP response with status 404 or 500 is a response. The
body can still fail after status and headers arrive. See I/O for the
0.2 http-error-code classifier.

### Fields and transport options

| Declaration | Effect and authority | Behavior |
| --- | --- | --- |
| fields.constructor, from-list | `HttpFields` on a factory | Create mutable empty fields or validate all supplied name and byte-value pairs. Reject invalid or forbidden entries. |
| fields.get, has | `HttpInspect` on fields | Match names without regard to case. Preserve repeated values. Missing yields an empty list, distinct from one empty value. Invalid names yield false for has. |
| fields.entries in 0.2, copy-all in 0.3 | `HttpInspect` on fields | Copy pairs in serialization order with original casing and raw value bytes. |
| fields.set, delete, append | `HttpEdit` on mutable fields | Replace all values, remove all or add one. Deleting a missing name succeeds. Preserve header-error for invalid syntax, forbidden names and immutable handles. In 0.3 preserve size-exceeded on construction or growth. |
| fields.get-and-delete in 0.3 | `HttpEdit` and `HttpInspect` on mutable fields | Return all prior values and remove them in one operation. An immutable handle fails. |
| fields.clone | `HttpFields` on readable fields | Make an independent mutable deep copy, including from immutable headers. |
| request-options.constructor in both versions, request-options.clone in 0.3 | `HttpOptions` on the factory or readable options | Construct defaults in both versions. Clone makes an independent mutable copy. |
| connect-timeout, first-byte-timeout, between-bytes-timeout in 0.2, get-connect-timeout, get-first-byte-timeout, get-between-bytes-timeout in 0.3 | `HttpInspect` on request-options | Read optional transport limits for connecting, receiving the first response body byte and waiting between body chunks respectively. |
| set-connect-timeout, set-first-byte-timeout, set-between-bytes-timeout | `HttpOptions` on mutable request-options | Set or clear the corresponding duration. Unsupported settings fail with unit in 0.2. In 0.3 preserve not-supported, immutable and other with its optional diagnostic. These limits do not bound the whole task. |

### Message metadata

Use `HttpInspect` to borrow a message for each getter. Use `HttpEdit`
to change an owned outgoing 0.2 message or a mutable 0.3 message.
A setter returns unit failure for invalid syntax or status. Validate the
combined message again at dispatch even when every setter succeeded.

| 0.2 receiver and methods | 0.3 receiver and methods | Meaning |
| --- | --- | --- |
| incoming-request and outgoing-request method, path-with-query, scheme, authority | request.get-method, get-path-with-query, get-scheme, get-authority | Preserve custom method and scheme strings. Absent path means empty path and query. An absent scheme allows host selection. |
| outgoing-request.set-method, set-path-with-query, set-scheme, set-authority | request.set-method, set-path-with-query, set-scheme, set-authority | Set a method token or the specified URI component. Preserve optional values. |
| incoming-response.status, outgoing-response.status-code | response.get-status-code | Read the numeric status. |
| outgoing-response.set-status-code | response.set-status-code | Replace the status with a valid code. |
| incoming-request.headers, outgoing-request.headers, incoming-response.headers, outgoing-response.headers | request.get-headers, response.get-headers | Return immutable fields. Drop 0.2 children before moving or dropping the message. |
| No getter | request.get-options | Return an optional immutable child. Drop before ordinary disposal or forwarding. The consume-body exception below preserves existing references. |

### Exchanges in 0.2

| Declaration | Effect and authority | Progress and result |
| --- | --- | --- |
| outgoing-request.constructor, outgoing-response.constructor | `HttpMessage` on the factory and owned headers | Move headers. Start a GET with absent URI components or a response with status 200. |
| incoming-handler.handle | `HttpServe` on the exported invocation | Take the incoming-request and its response-outparam. Set the final result before return. The host supplies an error if omitted. |
| response-outparam.send-informational | `HttpReply` on the pending reply | Gate on `informational-outbound-responses`. Move headers but retain the reply. Allow multiple 100 through 199 messages. Other codes yield HTTP-protocol-error. Unsupported hosts return internal-error. |
| response-outparam.set | `HttpReply` on the pending reply | Consume the reply once with an outgoing-response or error. Body work can continue after commitment. There is no delivery result here. |
| outgoing-handler.handle | `HttpSend` on the client | Move outgoing-request and optional options. Invalid or denied requests can fail immediately. Otherwise return a future-incoming-response. |
| future-incoming-response.subscribe, get | `HttpSend` on the pending exchange | Wait on a pollable. Take an incoming-response or protocol failure once. |
| incoming-request.consume, incoming-response.consume | `HttpBodyRead` on the message | Acquire its incoming-body once. A second attempt returns unit failure. |
| incoming-body.%stream, finish | `HttpBodyRead` on that body | Acquire at most one input child. Drop it even on early stop before moving the body into finish. Obtain a future-trailers. |
| future-trailers.subscribe, get | `HttpBodyRead` on the trailer future | Wait on a pollable. Take optional immutable trailer fields or an HTTP error once. Drop trailer children before the future. |
| outgoing-request.body, outgoing-response.body | `HttpBodyWrite` on the message | Acquire one outgoing-body before transferring the message. Repeated acquisition fails. |
| outgoing-body.write, finish | `HttpBodyWrite` on that body | Take one output child. Drive the transfer, drop the child and move body and optional trailers into finish. Preserve Content-Length mismatch. Unfinished drop signals corruption. |

For both future resources a missing outer option means pending. A present
outer error means already taken. Only the first ready get returns the
inner result. Never wait for response completion before allowing the
request producer to progress. A server can take a body, commit the
response, then write it under backpressure.

### Exchanges in 0.3

| Declaration | Effect and authority | Progress and result |
| --- | --- | --- |
| request.new, response.new | `HttpMessage` on the factory plus `HttpBodyWrite` for the supplied producer | Move headers, optional bytes, trailer future and request-only optional options. Use the same GET and 200 defaults. Absent contents mean zero bytes. Retain the distinct transmission result future. |
| request.consume-body, response.consume-body | `HttpBodyRead` on the message | Move the message and supply a future reporting the consumer's handling result. Existing header and option references remain valid. Drain bytes before awaiting optional trailers or failure. |
| client.send | `HttpSend` on the client | Move the request. Await a response or HTTP error. A linked client can deny all sends. |
| handler.handle as export | `HttpServe` on the invocation and `HttpReply` for its result | Take a request. Return a response or HTTP error asynchronously. There is no response-outparam. |
| handler.handle as middleware import | `HttpForward` on the designated upstream | Move the request to that handler. Await a response or HTTP error. |
| filter-handler.handle-request | `HttpFilter` on the request phase, plus `HttpForward` or `HttpReply` for the chosen action | Await forward with an owned request, respond with an owned response or return an HTTP error. Respond skips the origin. |
| filter-handler.handle-response | `HttpFilter` and `HttpReply` on the response phase | Take the origin response and asynchronously return the resulting response or HTTP error. |

Resolve the producer's trailer future after closing contents, including
when there are no trailers. A trailer error closes the connection.
Drive transmission concurrently with the receiving handler. Awaiting
transmission before handing off the message can deadlock. Report handling
failure through the consumer result future. Keep it separate from the
producer's transmission result and the trailer result.

Gate both filter phases on `http-filter`. They can run on different
instances. A service can receive zero or many calls, including overlapping
calls. Keep work on the originating task for attribution or apply component
backpressure to serialize calls. Isolate grants per invocation. The 0.3
service world's required stdin supplies EOF.

Test repeated header names with empty values, immutable edits and mutable
clones, invalid scheme and authority combinations, unsupported timeouts,
a denied send and a valid error status. In 0.2 test a pending get, a
second take, informational then final responses and a body shorter than its declared
length. In 0.3 fail trailers after bytes, return a response before upload
completion, interleave two callers and split filter phases across instances.

## Historical snapshot-01

Use only the 45 exports in the [snapshot WITX](https://github.com/WebAssembly/WASI/blob/snapshot-01/phases/snapshot/witx/wasi_snapshot_preview1.witx)
and its [type definitions](https://github.com/WebAssembly/WASI/blob/snapshot-01/phases/snapshot/witx/typenames.witx).
The stock targets reject this entire module. These contracts describe a
separate legacy binding. Later Preview 1 additions do not belong here.

Each call except proc_exit returns errno synchronously and can block.
Preserve errno, including badf, notcapable, again, intr and overflow.
Read result slots only on success. Use checked guest memory ranges,
alignment, record layouts and little-endian lengths. Check pointer arrays,
nested scatter and gather ranges and total counts before dispatch. Pin
buffers through return. Do not retain guest pointers. Treat a trap as
execution failure even if the host already changed state.

Keep descriptor numbers in a private owner table. Bind each to a live
grant, descriptor kind, base rights, inheriting rights and flags. Require
the WITX right for each operation and the named effect. Invalidate stale
owners on close and replacement even if the host reuses the number.
Apply the same directory confinement policy to each path operand. Pass
length-delimited paths without lossy conversion. Preserve lookup flags
and distinguish link contents from the destination name.

| Exports | Effect and authority | Progress, result and failure |
| --- | --- | --- |
| args_sizes_get, args_get | `Arguments` on launch arguments | Size the pointer array and byte area, then copy and validate each terminated argument within that area. |
| environ_sizes_get, environ_get | `Environment` on launch environment | Use the same two-call protocol for terminated name=value entries. Reject inconsistent counts or pointers. |
| clock_res_get, clock_time_get | `ClockResolution` for resolution, `WallNow`, `MonoNow` or `CpuTime` for the selected clock | Preserve clock ID, nanosecond units and requested precision for time reads. Scope CPU time to the process or thread. Reject unsupported clocks. |
| fd_prestat_get, fd_prestat_dir_name | `WasiPreopens` on a supplied preopen | Inspect kind and name length before copying that many bytes. Never infer an owner from the name. |
| fd_fdstat_get, fd_filestat_get | `WasiStat` on the descriptor | Read type, flags and both rights sets, or object metadata respectively. |
| fd_fdstat_set_flags | `FdFlags` on the exclusive descriptor | Replace supported status flags. Update append and nonblocking behavior only on success. |
| fd_fdstat_set_rights | `FdRestrict` on the exclusive descriptor | Reduce base and inheriting rights permanently. An attempted increase fails with notcapable. |
| fd_advise, fd_allocate | `WasiAdvise`, `FdAllocate` respectively on the file | Hint access or reserve a checked range. Allocation can extend the file and fail for lack of space. |
| fd_filestat_set_size, fd_filestat_set_times | `WasiResize`, `WasiSetTimes` respectively on the file | Change length or selected timestamps. Reject contradictory explicit and now flags. |
| fd_read, fd_write | `FdRead`, `FdWrite` on the corresponding direction | Scatter or gather in order. Return the actual byte count. Respect cursor, append and nonblocking flags. Zero on a positive regular file read means EOF. |
| fd_pread, fd_pwrite | `WasiFileRead`, `WasiFileWrite` on a seekable file | Use the supplied offset and return the actual count without changing the cursor. |
| fd_seek, fd_tell | `FdSeek`, `FdTell` on a seekable descriptor | Apply signed displacement relative to start, current position or end, or query the position. Return the absolute offset. Preserve a nonseekable error. |
| fd_readdir | `WasiList` on a directory | Start at the supplied cookie. Decode complete records and names. Retry a truncated last record at its prior cookie with more space. A short buffer fill marks the end. |
| fd_datasync, fd_sync | `WasiSync` on the file | Wait for data integrity or full integrity. Preserve deferred write failures. |
| fd_close | `FdClose` on the owned descriptor | Consume once and report close errno. Do not retry a possibly reused number. |
| fd_renumber | `FdRenumber` on source and destination slots | Atomically move the source over the destination. On success retire displaced ownership and transfer the source grant. |
| path_open | `WasiOpen` on the base plus `WasiDirectoryWrite` for mutation | Check requested rights against inheriting rights, flags and policy. Bind the returned number and effective rights. Never assume sequential allocation. |
| path_create_directory, path_remove_directory, path_unlink_file | `WasiDirectoryWrite` on the base | Create a directory, remove an empty directory or unlink a non-directory entry. Preserve type and not-empty failures. |
| path_filestat_get, path_filestat_set_times | `WasiStat`, `WasiSetTimes` on the base | Apply lookup flags to read metadata or update selected timestamps. |
| path_link, path_rename | `WasiLink` on source plus `WasiDirectoryWrite` on destination for link, `WasiRename` on both for rename | Create a hard link with source lookup flags or move the entry. Preserve conflicts and cross-device errors. |
| path_readlink, path_symlink | `WasiReadLink`, `WasiSymlink` on the base | Return the counted target bytes or store link text at a new path. A full read buffer can mean truncation. Never assume termination. |
| poll_oneoff | `Poll` on each authorized clock or descriptor subscription | Wait on a nonempty array. Bound the returned event count. Preserve userdata, event type, per-event errno, byte hints and hangup flags separately from call errno. Honor absolute and relative timers. |
| proc_exit, proc_raise | `ProcessExit`, `ProcessSignal` respectively on the process | Exit with the full status without return, or raise the requested signal. A delivered signal can terminate execution before return. |
| sched_yield | `Yield` on the scheduler | Relinquish execution voluntarily. Success gives no evidence about which other tasks ran. |
| random_get | `Entropy` on the secure source | Fill the entire buffer or fail. The call can wait for randomness. Discard output on error. |
| sock_recv, sock_send | `SocketReceive`, `SocketSend` on an existing socket | Scatter or gather with the specified flags. Preserve counts, peek and wait-all semantics and receive truncation flags. A zero-byte datagram is data. |
| sock_shutdown | `SocketShutdown` on the socket | Disable the requested directions. Keep ownership until fd_close. |

Test the legacy binding with an overflowing pointer array, an out-of-range
argument pointer, a rights increase, a truncated directory name and a
descriptor number reused after renumber. Check that positioned I/O leaves
the cursor unchanged. Deliver two poll events with distinct userdata and
one event error. Test a peek followed by receipt of the same packet.
On both stock component targets verify rejection before the first legacy
call, even when the host happens to export the module.
