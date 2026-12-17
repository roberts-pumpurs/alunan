# Standard library protocols beyond the first milestone

Use the [registry](registry.md) for all effect and capability names.
The [native operations](native-operations.md) define individual requests.
These protocols define their composition. Check each option against the
selected [Mach](mach-contracts.md) or [WASI](wasi-contracts.md) contract
before choosing an implementation. Platform-specific effects remain
visible through handlers. A wrapper cannot silently weaken a guarantee.

## Files and publication

The [native listing](../adr/0174-directory-listing.md) implements
readDir for one managed directory and closes the cursor before the
first visit. [walkDir](../adr/0189-directory-walk.md) adds one level
of child directories. [walkTree](../adr/0320-recursive-directory-walk.md)
visits a full subtree with one caller buffer and one cursor per active
directory. Reading a listed name requires a separate directory grant.
The [native replacement](../adr/0175-file-publication.md) implements
replaceFile for a single component in a managed local directory.

* readDir borrows a qualified directory, opens one cursor, consumes whole
  entries under FsList and releases the cursor on every exit. Treat a
  continuation as opaque and valid only for that cursor. walkDir adds
  FsInspect and FsOpenRead for traversal. Do not follow links implicitly.
  Bound depth and total work or declare Stall. A deleted entry can vanish
  between enumeration and lookup. Report it with the relative name.
* writeFile opens with FsOpenWrite and FsTruncate, adds FsCreate only
  for a create-capable variant, loops under FsWrite and finishes under
  FsClose. A failed transfer can leave a truncated file. appendFile uses
  FsOpenAppend and FsAppend. Never emulate append with a seek.
* replaceFile takes a directory, destination and bytes. Reserve a fresh
  sibling under FsCreate and FsOpenWrite with exclusive creation.
  Bound collision attempts. Random name generation also needs Entropy.
  Write the complete payload, sync it under FsSync and close. On any
  failure before publication remove only the temporary entry this
  operation owns under FsRemove. Preserve cleanup failures.
* Publish with one [rename](https://man7.org/linux/man-pages/man2/rename.2.html)
  under FsRename and destination replacement permission. Require host
  control over temporary names throughout the operation. Refuse cross-device
  replacement. Never substitute copy and delete. If rename commitment
  is uncertain report UnknownProgress and avoid removing a reused name.
  For durable replacement require a sync-capable directory and request
  [directory sync](https://man7.org/linux/man-pages/man2/fsync.2.html)
  under FsSync on that directory. Failure at this point returns Published
  with the sync error. A caller must not replay publication.
* Test a collision, a short write, failed file sync, failed close, a
  competing rename, a failed unlink and failed directory sync. Assert
  destination contents and the exact names still owned after each step.

## Connections and messages

Resolve takes a host name and service under a resolver grant. Return
a bounded sequence of typed endpoints. Apply address and port policy
to every selected endpoint, including retries. A numeric address skips
resolution. A hostname check alone cannot authorize an arbitrary address.
A native resolver can use local files and remote services. Declare
Resolve for the service and propagate any separate direct reads or sends
made by an Alunan implementation.

The [native named connection](../adr/0150-resolved-tcp.md) keeps the
approved sequence inside the provider. It exposes the connected stream
to the visitor. Applications cannot enumerate the answers.

Create an unbound socket under SocketCreate. Bind explicitly under
NetBind or check implicit local selection within the connection policy.
For a server, NetListen yields a listener and NetAccept yields an
independent connected owner. For a client, NetConnect either succeeds,
fails or leaves one pending attempt. After readiness inspect the
[connection result](https://man7.org/linux/man-pages/man2/connect.2.html)
under SocketOptionRead. On failure close the socket. Retry with a fresh
owner. A timed connection also needs the selected wait and clock effects.

NetSend and NetReceive preserve byte progress for streams. Zero received
on a nonempty stream request means peer EOF. For datagrams an empty
message is a message. Preserve source, message boundary and truncation.
Never split one datagram into multiple sends to handle a short count.
NetShutdown closes selected directions. HandleClose releases the owner.
For [ancillary data](https://man7.org/linux/man-pages/man2/recvmsg.2.html)
validate every transferred handle, close rejected descriptors and
surface control truncation. No imported owner inherits a local grant
just because its number matches an earlier one.

[readTransferred](../adr/0205-read-only-descriptor-transfer.md) sends
one inherited read-only regular file over a private Unix datagram pair
on macOS and Linux. The launcher selects the same file for export,
import, and read. The provider closes the received copy and both sockets
before returning a byte count or a transfer error. The original file
stays open and shares its offset with the copy. The launcher must
control other users of that offset.

Test an allowed name resolving outside the permitted network, pending
connect followed by refusal, peer EOF with live output, a zero-byte
datagram, a truncated control list and a received descriptor with a
foreign scope. Require complete cleanup after partial acceptance.

## Events, async work and cancellation

Assign each registration a generation and each outstanding request an
identity. A readiness event only licenses another attempt. Recheck
WouldBlock after wake. Discard events for retired generations before
dereferencing a caller object. Preserve timeout, interruption, readiness
and overflow as distinct results. Rebuild a watch snapshot after event
loss before promising current state.

For an [asynchronous queue](https://man7.org/linux/man-pages/man7/io_uring.7.html)
reserve storage, validate the entire submitted set and publish only
authorized entries. Return ownership of unaccepted entries immediately.
Keep accepted buffers pinned until terminal evidence. Account for
multiple completions and links explicitly. Reject a mode where the
provider cannot prove final release. A cancellation completion belongs
to the cancellation request. The original request retains its identity.
Drain both before reuse. Call the user's completion handler once per
promised result under its declared effects.

Test an accepted prefix, a completion before cancellation, cancellation
before completion, a stale wake after descriptor reuse and shutdown with
a borrowed buffer. Neither timeout nor a dropped observer permits early
buffer reuse.

## Children, threads and signals

The [native child provider](../adr/0173-supervised-child.md) implements
one fixed launch policy. The launcher selects the executable. The
provider keeps the child owner until a terminal wait. The following
rules also cover proposed policies with arguments and descriptor grants.

Spawn takes a qualified executable, explicit arguments, an environment
snapshot, working directory and an allowlist of inherited capabilities.
Reading ambient launch arguments or environment requires Arguments or
Environment. Supplied immutable data needs neither effect. Process-wide
changes require their own grants. Pass only approved descriptors and
charge HandleExport per transfer. Require an enforcement mechanism for
any promised restriction on the child. Otherwise refuse that promise.
A successful start returns one child owner. A launch failure and a
child that exits with an error are distinct results.

ChildWait observes or consumes a terminal result once. Preserve exit
status, signal termination and resource usage separately. A timeout
returns a live child. SignalSend requires a stable authorized target.
A signal request never proves exit. Exec replaces the image and has no
normal successful return. Resolve live owners before replacement.
Do not expose a raw process clone that duplicates linear obligations.

The thread runtime validates the captured values and callback effects.
Transfer owners once. Reject a borrow whose lifetime ends before join.
A detached task may retain only independently owned or static data.
Block ordinary Alunan execution in asynchronous signal context. Convert
authorized signals to events and invoke typed handlers in normal execution.

Test a missing executable, a child exiting immediately, a signal race,
an expired process identity and double wait. Reject a callback adding
output without a corresponding effect at the launch site.

## Mappings and synchronization

The [native shared reader](../adr/0219-read-only-shared-memory.md)
implements a read-only System V attachment with a checked byte range.
The provider detaches it on return, including after cancellation.
File mappings, protection changes and word waits remain proposals.

A [mapping](https://man7.org/linux/man-pages/man2/mmap.2.html) owns its
range independently of the creating descriptor. Check length, page
alignment, offset and protection before admission. Track file backing
and visibility. Keep shared or device-backed memory behind explicit
SharedRead and SharedWrite accessors. Ordinary slices require a stable
lifetime and exclusion of external mutation and invalidation. If a
backing file can shrink, require a provider that contains faults or
refuse the slice. Do not promise that unmap flushes data.

MapSync requests writeback. Protect, Remap and Unmap require exclusive
access to affected ranges. Reject overlap with live loans, including
pending asynchronous operations. Preserve unaffected owners. On partial
failure quarantine the unknown subrange. No executable access follows
from a writable grant.

For a [word wait](https://man7.org/linux/man-pages/man2/futex.2.html)
check the predicate under the synchronization protocol before sleeping
and after every wake. Compare the observed value at suspension. Keep
storage stable until deregistration. A wake is no proof of ownership.
Specify bounded retry or Stall. Test spurious wakeup, timeout, reuse
of a word address, concurrent unmap and failed protection change.

## Time, identity and external services

Use a single monotonic origin for a deadline. Convert relative waits
once and recompute remaining time after interruption. Never restart the
original duration. Separate reading time from waiting. Periodic timers
retain an owner until deletion. Record overruns when supplied. Wall clock
changes must not alter an elapsed-time deadline.

Keep principal and namespace changes in a host-controlled context.
Serialize transitions with affected grant issuance. Reject a transition
when outstanding grants cannot be reconciled. A sampled user ID, group
or file mode never authorizes a later operation. Apply the same rule to
policy updates, device commands, system inspection and audit controls.
Private runtime actions have no general library entry point.

Test backward wall time, timer expiry during cancellation, an invalidated
namespace, unknown policy selectors and a query-only grant presented to
a mutating command. Require refusal without any fallback to a broader
service.
