# Implementing std in Alunan

## Work from the caller down

Start with [line](../../src/library/line.alu) and follow its call to
[writeAll](../../src/library/writeAll.alu). The library chooses the
newline and loops over short writes. The original [streaming grep](../../examples/stream.alu)
uses the older `Stdout.line` adapter through an Output handler.
A memory handler can implement that same interface without stdout
permission.

The [first milestone](contracts.md) selects the initial host operations.
The table includes proposed helpers. Declare effects on
[private helpers too](../adr/0007-explicit-effects.md).

| Library function | Result on success | Required effects |
| --- | --- | --- |
| core.bytes.find, splitAt, checkedAdd | index, borrowed views or checked value | None |
| [core::fmt::formatInto](../adr/0156-unsigned-division.md#decimal-output) | decimal byte count bounded by the destination length | None |
| [byte_fields package](../adr/1105-byte-fields.md) functions splitField, fieldEnd and trimAscii | borrowed fields or offsets into the original bytes | None |
| [core::fmt::formatMatchInto](../../src/library/formatMatchInto.alu) | byte count for `path:line:text` including the final LF | None |
| [core::uri](../adr/0167-websocket-upgrades.md) functions validHttpHost, validOriginForm and validHttpTarget | whether the borrowed bytes satisfy the selected grammar | None |
| io.writeAll and io.line on stdout | Unit | Stdout, Stall |
| io.writeAllWhenReady on native stdout | Unit | Stdout, Stall, Suspend |
| io.readExact on stdin | filled destination | Stdin, Stall |
| io.visitLines on stdin | whether any visit returned true | Stdin, Stall, Alloc<A>, Free<A> and callback effects |
| net.readExact on a TcpStream | Unit | NetReceive, Stall, Suspend |
| net.sendAll and net.sendAllBefore on a TcpStream | Unit | NetSend, Stall, Suspend |
| [fs.readDir](../adr/0174-directory-listing.md) | byte count for complete names, including zero terminators | FsList, Stall |
| [fs.visitDir](../../src/library/visitDir.alu) | whether every visitor call returned true | FsList, Stall and callback effects |
| [fs.walk.walkEntries](../adr/0189-directory-walk.md) | bytes used for tagged relative names at two levels | FsList, FsInspect, FsOpenRead, Stall |
| [fs.walk.walkDir](../../src/library/walkDir.alu) | whether every visitor call returned true | FsList, FsInspect, FsOpenRead, Stall and callback effects |
| [fs.walk.walkTree](../adr/0320-recursive-directory-walk.md) | whether the visitor completed a recursive traversal in host order | FsList, FsInspect, FsOpenRead, Stall and callback effects |
| [shared.readShared](../adr/0219-read-only-shared-memory.md) | one byte at an offset within the granted range | SharedInspect, SharedAttach, SharedRead, SharedDetach |
| [process.runChild](../adr/0173-supervised-child.md) | exit status | Spawn, ChildWait, SignalSend, Stall |
| [process.appendToolEntry](../adr/0402-granted-tools.md#arguments-and-environment) | updated byte count or an error before writing | None |
| [process.runTool](../adr/0402-granted-tools.md) | child exit status, kept byte counts and separate truncation flags | Spawn, ChildWait, SignalSend, Stall |
| [process.runToolPair](../adr/0406-tool-pair.md) | two captures in request order, with `ALUNAN_PARALLEL_TOOLS=1` and both tool grants | Spawn, ChildWait, SignalSend, Stall |
| [fs.transfer.readTransferred](../adr/0205-read-only-descriptor-transfer.md) | bytes read into the destination through one received file | HandleExport, HandleImport, SocketPair, NetSend, NetReceive, HandleClose, FsRead, FsClose, Stall |
| [fs.publish.replaceFile](../adr/0175-file-publication.md) | Unit after file and directory sync | FsOpenWrite, FsCreate, FsWrite, FsSync, FsClose, FsRemove, FsRename, Stall |
| [wasi.readPreopened](../adr/0176-wasi-input.md) on 0.2.12 and [0.3.3](../adr/0209-wasi-file-stream.md) | complete file length bounded by destination | WasiPreopens, WasiOpen, WasiFileRead, Stall |
| fs.append on an AppendFile<S> | Unit | FsAppend<S> |
| fs.record on an AppendDir<S> | Unit | FsOpenAppend<S>, FsAppend<S>, FsClose<S> |
| fs.recordSynced | Unit | fs.record set plus FsSync<S> |
| fs.readInto on a ReadFile<S> | count | FsRead<S> |
| [fs.readAt](../adr/0610-positioned-file-reads.md) on a ReadFile<S> | count at the requested offset, sequential position unchanged | FsRead<S> |
| [file_reader::readFile](../../examples/file-reader/README.md) on a ReadDir<S> with allocator A | owned Buffer<A> | FsOpenRead<S>, FsRead<S>, FsClose<S>, Alloc<A>, Free<A>, Stall |
| fs.copy on borrowed read and append handles | bytes appended | FsRead<Source>, FsAppend<Dest>, Stall |
| time.elapsed between two supplied marks | duration | None |
| time.elapsedSince reading the current mark | duration | MonoNow |
| random.fillAll | Unit | Entropy, Stall |

The bounded loops above assume the checker can prove progress from a
positive count. Where the prototype cannot establish that fact, require
Stall until it can. A growing file supplies no finite input bound.
The table assumes bindings without dynamic allocation. Preserve any
additional allocation requirements on every caller.

## Parallel workers

The [WebSocket server](../../examples/websocket/src/bin/server.alu)
calls `std::thread::parallel(worker)`. It requires `Threads` and all
effects of `worker`. Grant `ALUNAN_THREADS=all` to let the provider
start one worker per available CPU. The callback receives its index
and group size. The [provider](../adr/0082-scoped-parallelism.md)
reserves the job table and thread stacks. The callback receives no
allocator. Use `Threads.stopping()` to observe a shutdown request.
A failed launch returns 2 before any callback starts.

[consumeOnWorker](../adr/0178-worker-buffer.md) moves one buffer into a
joined scope. The worker borrows its bytes. The parent frees the owner
using the original allocator. Grant `ALUNAN_THREADS=one` for this call
alone. A program that also starts a parallel group needs `all`.

Use [mutateOnWorker](../adr/0213-mutable-worker-loan.md) to keep the
buffer. Pass `&mut buffer` and a named worker that takes `&mut [u8]`
and returns `Int`. The parent sees the edits after join and still owns
the release. The call requires `Threads`, `Stall`, the worker's effects
and the same launch grant as `consumeOnWorker`.

Use [splitOnWorkers](../adr/0237-split-worker-loan.md) when two workers
can edit separate parts of the same buffer. The
[example](../../tests/library/split-workers.alu) splits five bytes
at two. Worker zero gets `ab` and worker one gets `cde`. The parent
sees `LLRRR` after both join. Each callback receives its index and
a mutable slice. Require the same effects as `mutateOnWorker` and
grant `ALUNAN_THREADS=all`. A split past the initialized length,
fewer than two available CPUs or a failed second start returns 2
without calling either worker. Cancellation keeps completed writes.

Use [partitionOnWorkers](../adr/0279-partition-worker-loan.md) to
choose the number of workers. Call
`partitionOnWorkers(&mut buffer, count, worker)` with the same
callback type, effects and grant as `splitOnWorkers`. A zero count
or a count above `Threads.count()` returns 2 without running callbacks.
The provider divides initialized bytes evenly. The first workers
each get one extra byte if the division leaves a remainder.
For five bytes and three workers, the slice lengths are 2, 2 and 1.
With six workers, the last slice is empty. The parent sees the edits
after all workers join.

Use [cutOnWorkers](../adr/0285-worker-cuts.md) when a worker needs whole
records. The [example](../../tests/library/cut-workers.alu) passes
`&[WorkerCut { at: 2 }, WorkerCut { at: second }]` to
`cutOnWorkers(&mut buffer, cuts, worker)`. When the input read returns
five bytes, the three workers see `a|`, `bb|` and `ccc|`. Repeated offsets
give a worker an empty slice.
The same callback type, effects and grant apply. If the offsets decrease,
exceed the initialized length or require more workers than available CPUs,
the call returns 2 before starting any worker.

## Bounded standard input and output

On macOS and Linux, [standard streams](../adr/0170-inherited-streams.md)
use the descriptors open at command entry. A closed stream stays
unavailable even if a file or socket later gets the same number.

The [input helpers](../../src/library/stdin.alu) take a mutable slice.
Use `readExact` when another message can follow. It stops as soon as
the slice fills. `UnexpectedEof(n)` and `Read(n, cause)` report the initialized
prefix. Use `readToEnd` for one complete input. Its success count fits
the slice by construction. A full buffer requires a one-byte probe for
EOF. If the probe consumes a byte, the call returns `TooLong`. The
[WebSocket client](../../examples/websocket/src/bin/command/mod.alu) uses
this distinction to reject oversized messages before connecting.

[writeAll](../../src/library/writeAll.alu) returns
`Uncertain(n, cause)` when the host reports an error after confirming
n bytes. The last request can have written more. A successful zero
count on nonempty input gives `WriteZero(n)`.
[line](../../src/library/line.alu) propagates these failures and
uses [NewlineFailure](../adr/0119-stream-failures.md) for the LF byte.

On macOS and Linux, `Stdout.writeWhenReady` and `Stderr.writeWhenReady`
wait for space when a direct write would return `WouldBlock`. Both
need `Suspend` and can return a short count. Use `writeAllWhenReady`
for a whole buffer on stdout. It reports the same failures as `writeAll`.

If a [connection callback](../adr/0171-task-output.md) can write to
either stream, supply that stream with `O_NONBLOCK` or leave it closed.
This includes direct writes. Run `alunan explain --host` to see which
streams the launcher checks.

## Lines on stdin

[visitLines](../../src/library/visitLines.alu) lends each line to a
callback. It strips one LF and preserves CR, NUL and non-UTF-8 bytes.
Two adjacent LF bytes delimit an empty line. EOF delivers a final
nonempty suffix. A read error discards the unfinished line.
A true reply records a match and scanning continues. The first
read, allocation or callback error ends the call.

The [matcher](../../examples/line.alu) binds its pattern to `visit`.
Follow the callback to find the output handler. A complete line in
one read borrows the 8192-byte chunk. Split lines can grow until
the supplied allocator refuses a request. Use `readToEnd` for a
fixed bound on the entire input.

## File transfers

Pass a [managed grant](../adr/0120-managed-directories.md) to commands
that take a directory. For `&ReadDir<Config>`, set
`ALUNAN_DIR_READ_Config=managed:/srv/config`. Use the
[access mode and policy name](../adr/0121-directory-inputs.md) to
choose the key. The launcher must control that tree for the lifetime
of the command.

[readInto](../../src/library/readInto.alu) makes one request. The
checker carries the upper bound on the count into
[readFile](../../examples/file-reader/src/lib.alu) and [copy](../../src/library/copy.alu).
Copy rejects empty scratch before either request. A failure carries
the confirmed count and the read or write cause. The count excludes
any uncertain progress on the last write.

## TCP transfers

The native launcher reads [numeric endpoints](../adr/0149-numeric-tcp-grants.md)
from ALUNAN_LISTEN and ALUNAN_CONNECT. Use `127.0.0.1:8080` for IPv4
loopback or `[::1]:8080` for IPv6 loopback. A listener accepts one
family. The HTTP Host field cannot change the destination.

[withConnection](../../src/adr_0071_host_environments/connect.alu)
combines the callback status or setup error with the result of close.
It requires NetConnect, NetClose, Stall, Suspend and the callback's
effects. Inside [withConnections](../../examples/runtime/README.md), a pending
connect yields to the worker's other tasks.
Match [FinishError](../adr/0126-tcp-scope-results.md) to distinguish
a refused connection, a failure after a reply and two failures in
the same scope. The [visitor result](../adr/0145-typed-tcp-results.md)
can be a scalar, a scalar union or a fieldless enum. The caller receives
the same type in `Ok` and in the first field of `FinishError.Cleanup`.

Use [withResolvedConnection](../adr/0150-resolved-tcp.md) to add
Resolve. Set ALUNAN_RESOLVE to a host and port such as `localhost:8080`.
ALUNAN_CONNECT grants up to eight numeric endpoints separated by commas.
The host tries only matching endpoints, in resolver order, and calls
the visitor at most once. A numeric call always selects the first
endpoint. Lookup can block, so a connection handler must use numeric TCP.

When the caller supplies the destination, use
[withResolvedConnectionTo](../adr/0502-tcp-authority.md). Pass the
authority as the first argument and the visitor as the second, for
example `withResolvedConnectionTo(authority, bind(connected, authority))`.
Use the exact case of the granted ASCII name and an explicit port
without leading zeros, as in `b"localhost:8080"`. A mismatch returns
`FinishError.Work(ConnectError.AddressDenied)` before lookup. A match
still requires a permitted numeric endpoint.

To bound a sequence of reads, call `NetReceive.deadline(stream, 10000u32)`
once. On success, pass the returned [ReadDeadline](../adr/0151-tcp-read-deadlines.md)
by shared loan to `NetReceive.readBefore(stream, &deadline, &mut dest)`.
The duration is in milliseconds. Nonempty reads at expiry return
`ReadError.TimedOut` without consuming buffered bytes. Empty reads
return zero. The [WebSocket parser](../../examples/websocket/src/handshake.alu)
uses one deadline for all the lines in a header block.

Use [readLineBefore](../../src/library/readLineBefore.alu) for a bounded
line including LF. A full slice without LF returns `LineError.TooLong`.
For a different delimiter, use [NetReceive.readUntilBefore](../adr/0172-delimited-reads.md).
It can return a short prefix before the delimiter arrives. Both calls
leave the following bytes in the stream.

The [frame loop](../../examples/websocket/src/frames.alu) installs
`DeadlineReads(&deadline)` around the decoder so every call to
`readExactWith` shares the same deadline across fragments.

Call `NetSend.deadline(stream, 30000u32)` once per frame. On success
pass the [WriteDeadline](../adr/0153-tcp-write-deadlines.md) to
`sendAllBefore(stream, &deadline, data)` for the header and again
for each payload chunk. Use `NetSend.writeBefore` to handle a short
write directly. A blocked write gets at most three seconds of the
remaining allowance. Expiry returns `WriteError.TimedOut`.

`NetReceive.wait(stream)` returns `Result<Unit, ReadError>`.
Match `Ok(_)` before reading. An idle connection can report
[`ReadError.Cancelled`](../adr/0123-transfer-cancellation.md) during shutdown.

[readExact](../../src/library/readExact.alu) and
[sendAll](../../src/library/sendAll.alu) return the confirmed count
and the cause on failure. The [count](../adr/0116-tcp-transfer-errors.md)
starts at zero for each call. The WebSocket client writes a header,
a mask and a sequence of chunks. A failure in the third chunk reports
only the prefix of that chunk.

## Random bytes and elapsed time

[Entropy.fill](../../src/adr_0071_host_environments/services.alu) returns
`RandomError.Range` before touching a slice longer than 256 bytes.
[fillAll](../../src/library/fillAll.alu) splits larger requests and
propagates the first failure. Discard the whole output on error.
The [WebSocket client](../../examples/websocket/src/frames.alu) obtains
the mask before writing the header.

Use [WallNow](../adr/0118-clock-domains.md) for a civil timestamp.
For an interval, borrow a mark from MonoNow. The compiler rejects a
WallInstant where a Mark is required.

```text
use std::time::{ClockError, Mark, MonoNow, elapsedSince};

fn expired(start: &Mark, limit: u64) -> Result<Bool, ClockError> needs MonoNow {
    let ns = elapsedSince(start)?;
    Ok(ns >= limit)
}
```

[elapsedSince](../../src/library/elapsedSince.alu) passes through the
clock's error. [elapsed](../../src/library/elapsed.alu) needs no clock
permission when the caller supplies both marks. It reports
`ClockError.Reversed` when the end precedes the start.
The [fault test](../../tests/library/provider-errors.alu) replaces
the native calls in a test executable. It checks a failed second
chunk, an invalid time fraction and a denied clock request.

## Transfer algorithms

* writeAll holds the remaining suffix and a confirmed byte count. Call
  Stdout.write on the suffix until empty. Advance by the checked count.
  On failure return the confirmed length, the cause and whether part
  of the last request may also have reached the destination. Never
  replay the confirmed prefix. Implement line by writing the payload
  and then one LF byte. Skip LF on payload failure. Tag a newline
  failure separately so callers know the payload succeeded.
* readExact advances a mutable suffix on each positive read. Zero before
  completion returns UnexpectedEof with the initialized length. Preserve
  that length on other errors. A positive read followed by EOF succeeds
  when the first read filled the destination. Make no extra probe.
* The append method in [ADR 0029](../adr/0029-scoped-io.md) is fs.append.
  It uses the same suffix loop with appendSome. A grant with
  append authority cannot select a write offset. fs.record opens once,
  runs fs.append, closes once and combines the results with finish.
  recordSynced requests sync only after all appends succeed. Always
  close after a sync failure. Never retry a whole record implicitly.
* readInto makes one request. The `file_reader` package opens first, reads into a
  nonempty fixed scratch buffer, then appends each prefix to the
  caller's growing buffer. On failure release the partial buffer and
  close. On EOF transfer the buffer into the work result, then close.
  A cleanup error retains that buffer in FinishError.Cleanup. Check
  length arithmetic before growth. Report overflow and allocation
  refusal distinctly. Treat file size hints as optional.
* copy requires nonempty caller scratch and borrows both handles.
  Fully append each prefix before reading again. Return confirmed
  progress on failure, including whether the final request is uncertain.
  Use checked totals. The read cursor can advance beyond bytes written.
  Reject empty scratch before either request. No implicit close or sync.

## Example review

For a three-byte match and a handler writing to a borrowed log, let
appendSome return 2, then 1. The handler appends LF separately. Three
host requests need only FsAppend<Logs>. Switching to recordSynced
introduces a directory argument and three additional effects. Replacing
the handler with a fixed memory sink removes all four file permissions.

For a handler that tees to stdout and the log, propagate both permissions.
Choose stdout first and stop on its failure. If logging fails after
stdout succeeds, return a log error that records stdout completion.
The operation provides no rollback. A missing grant cannot silently
switch the handler to a different sink.

## Extensions beyond the first milestone

Use [native contracts](native-operations.md), [Mach](mach-contracts.md)
and [WASI](wasi-contracts.md) for the full operation rules. The following
table summarizes the checks needed before enabling each family. Keep independent actions separate when a caller
must forbid one of them.

| Family | Darwin and Linux review points | WASI review point | Admission requirement |
| --- | --- | --- | --- |
| Directory traversal and metadata | getdirentries64, getdents64, fstatat, statx | descriptor.read-directory and stat-at | Bound iterator lifetime, name disclosure and link handling |
| Modify names and content | mkdirat, unlinkat, renameat, ftruncate | descriptor methods | Separate create, overwrite, truncate, remove and both rename scopes |
| Durable replacement | fsync, renameat, fcntl | sync and rename-at | Report whether failure preceded publication or followed it. Require directory sync support |
| Network | socket, bind, listen, accept, connect, sendto, recvfrom | sockets | Distinguish connecting, accepting, sending and receiving. Grant endpoints and directions |
| Name resolution | resolver library and its service dependencies | ip-name-lookup | Separate name disclosure from connecting to returned addresses |
| Process control | posix_spawn, execve, wait4, kill | cli/exit only for own exit | Define inherited grants, environment, child status and supervision |
| Identity and environment | getuid, getgroups, launcher arguments and environment | cli/environment | Distinguish supplied immutable values from ambient queries |
| Timers and readiness | kevent, epoll_wait, poll, timer calls | pollables or clock waits | Specify cancellation, timeout clock and ownership of registrations |
| Threads and synchronization | bsdthread_create, psynch calls, clone, futex | No portable thread grant here | Define shared access, wakeups and join obligations |
| IPC and descriptor transfer | pipe, sendmsg, recvmsg, Mach ports | No general descriptor transfer here | Revalidate imported capabilities and specify ownership on failure |
| Memory mappings | mmap, mprotect, msync, Mach VM | Component memory is separate | Track external loads, stores, aliasing and unmap lifetime |
| Terminal and devices | ioctl, IOKit, fcntl | terminal resources | Review each command and its argument type separately |
| System administration | sysctl, mount, reboot, setuid | No portable grant here | Require an explicit privileged profile |
| Dynamic loading | loader calls and executable mappings | Additional component imports | Preserve a closed set of reviewed callees or exclude foreign code |

For example, atomic replacement requires a fresh temporary name, exclusive
creation, complete writes, file sync, close, rename and directory sync.
Unlink the temporary file on failure before rename and preserve cleanup
errors. After rename a directory sync failure leaves the new name visible.
Reject this operation on the first milestone profile. See the [replacement protocol](protocols.md#files-and-publication) for the full contract.
