# First milestone host contracts

Use the [registry](registry.md) for all effect and capability names.
This milestone selects twelve requests from the [full specification](README.md). The names below describe library
interfaces. They add no source syntax. A binding is trusted to implement
the entire row, including checks that depend on the target. An ordinary
Alunan function cannot declare a foreign binding, mint a grant, cast a
descriptor or supply a replacement for a host operation.

## What a signature promises

Search for `FsAppend<Logs>` to find permission to request an append.
Expand [aliases](../adr/0029-scoped-io.md) and follow handler installations
and callback parameters to find indirect requests. Follow the file value
back to the grant to learn which object the call can reach. The launcher
knows its actual location. An effect gives an upper bound on the requests
a function can make on any path. It grants no access by itself.

Require all three checks at each host call.

1. The target has a binding for the operation. Diagnose a statically
   absent binding at build, check and run time, with the target and
   operation name. A library may type-check before a target is selected.
   Check the selected program and all linked handlers before execution.
2. The caller declares the effect with the exact scope. Propagate it
   through helpers, callbacks and installed handlers following
   [ADR 0001](../adr/0001-typed-effects.md). Separate nominal scopes even
   when their path patterns coincide. No permission follows from a name
   prefix or a larger glob.
3. The host supplies the service or the caller holds the matching live
   capability. At launch check required singleton grants. At acquisition
   check object type, mode, lifetime and host policy. Cache only facts
   guaranteed stable for the borrow. If a mutable alias can invalidate a
   fact, require exclusive control or reject the grant. An immediate
   recheck followed by a racy use cannot establish that fact.

Keep scope and effect evidence at compile time. Store the real handle,
stream state and any required runtime policy data. Give a successful
open one noncopyable owner. Borrow it exclusively for cursor and append
operations. Consume it once on close even after an error. A caller can
lend a file without lending permission to choose another path.

## Operation list

Each row returns Result with the listed success value. S names a
[scope](../adr/0030-generic-scopes.md). A byte destination is an
exclusive mutable slice. A source is a shared byte slice. No call
retains a borrow after returning. Stdin, Stdout, Stderr, WallNow, MonoNow and Entropy use launcher-provided singleton services.

| Operation and inputs | Success | Required effect | Failure family |
| --- | --- | --- | --- |
| Stdin.read into destination | count | Stdin | ReadError |
| Stdout.write from source | count | Stdout | WriteError |
| [Stderr.write](../adr/0125-standard-error.md) from source | count | Stderr | WriteError |
| ReadDir<S>.openRead with relative bytes | ReadFile<S> | FsOpenRead<S> | OpenError |
| AppendDir<S>.openAppend with relative bytes | AppendFile<S> | FsOpenAppend<S> | OpenError |
| ReadFile<S>.read into destination | count | FsRead<S> | ReadError |
| AppendFile<S>.appendSome from source | count | FsAppend<S> | WriteError |
| AppendFile<S>.sync with exclusive borrow | Unit | FsSync<S> | SyncError |
| File.close consuming either file kind | Unit | FsClose<S> | CloseError |
| Wall.now | WallInstant | WallNow | ClockError |
| Monotonic.now | Mark | MonoNow | ClockError |
| Random.fill into at most 256 bytes | Unit | Entropy | RandomError |

On macOS and Linux, [writeWhenReady](../adr/0171-task-output.md) extends
Stdout and Stderr. It has the same inputs, count and error family as
`write` and also requires `Suspend`.

File.close here denotes a method on each concrete owner. It offers no
conversion between file kinds. The counted appendSome call backs the whole-slice append method in
[the library](library.md). The first milestone has no seek, path
creation, overwrite, truncate, rename or delete grant. A read handle
starts at the granted cursor. A newly opened read handle starts at zero.

### Bytes and progress

* Empty buffers succeed with zero progress and no transfer. Only a
  successful zero read on a positive request means EOF. Return a
  positive short read immediately. Initialize exactly the reported
  prefix with input. Leave the suffix unchanged. Ignore destination
  contents after failure. Bound the count by the actual slice length
  as in [streaming input](../adr/0064-streaming-input.md).
* A positive write accepts a nonempty prefix up to the source length.
  A zero success becomes WriteZero. Acceptance does not promise that
  a peer consumed the bytes. A write error records whether this request
  transferred nothing or has unknown progress. A provider with an exact
  partial count returns the count before a later error. Never replay a
  request with unknown progress.
* Retry a native interrupted read or write only when no bytes transferred.
  Direct calls report WouldBlock to the caller. `writeWhenReady` waits
  for space before retrying. Never spin on WouldBlock. The host may block.
  [Stall](../adr/0045-termination.md) concerns program termination assuming
  each service returns. A stream loop with no bound still needs Stall.
* Append targets an existing regular file at its end on each request.
  Another writer can run between requests. A record split across writes
  can interleave. Sync requests file synchronization. It supplies no
  directory sync, atomic replacement or power-loss guarantee. Close
  releases the owner. It makes no implicit sync request.
  [Delayed write errors](../adr/0120-managed-directories.md#delayed-write-errors)
  survive a second failure during close. An interrupted sync returns
  `SyncError.Interrupted` without retrying.

### Scope and path checks

For the initial Logs policy use the exact [ADR 0029 matcher](../adr/0029-scoped-io.md#what-the-pattern-means).
Accept two nonempty components matching `*/*.log`. Each star consumes
at least one byte, excluding slash and NUL. Forbid a leading dot on
either component. Reject absolute paths, empty components, dot steps,
embedded NUL and case changes in the suffix. Match the bytes supplied.
Never normalize, decode with replacement or silently truncate them.

Reject known bad literals in the checker. At runtime check dynamic
names and intersect with the actual grant. Use a single stable copy for
matching and lookup. Bound scratch storage by the binding's path limit
including any trailing NUL. Report NameTooLong before lookup on overflow.
Resolve relative to the granted directory without symlinks in any
component or mount crossings. Validate a regular file on the same
descriptor. Close any rejected provisional handle inside the binding.
These internal actions belong to open. Only a returned owner introduces
a user close obligation. A hard link or later rename does not change
the promise about the name used at acquisition.

### Clocks and entropy

WallInstant contains signed 64-bit Unix seconds and nanoseconds in
0 through 999999999. Wall time can move backward. Mark contains unsigned
64-bit nanoseconds relative to one unspecified clock origin. Marks from
one live clock are nondecreasing. Compare only within that clock.
Expose elapsed time by checked subtraction. Do not promise that sleep
counts toward the interval. Check conversions before multiplication
and addition. Reject invalid fractions and overflow.

Random.fill uses a cryptographic source. The 256-byte cap fits the
[Darwin request limit](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/getentropy.2).
Reject larger requests before touching the destination. Success fills
the entire slice. Discard its contents on failure. No fallback to time,
a reproducible generator or an insecure random interface.

### Error mapping

Use a distinct error type per family. Share a cause vocabulary. Carry
the operation and optional native errno or WIT discriminant for diagnostics.
Branch on the portable cause. No diagnostic write occurs inside a binding.

| Observation | Cause and handling |
| --- | --- |
| Host has no adequate implementation or guarantee | Unsupported before a weaker request |
| Policy violation, EACCES, EPERM | Denied |
| ENOENT, ENOTDIR, ENAMETOOLONG | Missing, NotDirectory, NameTooLong respectively |
| Wrong kind, unsafe alias, invalid mode | InvalidGrant |
| EAGAIN on transfer or path race | WouldBlock on transfer, Retry on lookup |
| EPIPE or known closed output | BrokenPipe or Closed |
| ENOSPC, EDQUOT, EMFILE or ENFILE | NoSpace, Quota or HandleLimit |
| Transcoding failure on a stream | Encoding |
| Positive write makes no progress | WriteZero |
| Failed integer conversion or oversized entropy request | Range |
| Impossible provider count, invalid time fraction or violated binding invariant | BindingError, retire the bad provider |
| Native close interrupted | CloseUncertain, never retry |
| Other reported failure | Io with native detail when available |

Retain an open failure and provisional disposal failure together.
For a returned file use [finish](../adr/0018-finish.md) to preserve
work and close results. Platform notes refine the mapping for streams,
unsupported flags and encoding errors. A malformed provider must never
let a count escape its checked range.
