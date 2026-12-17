# Binding Darwin and Linux operations

The [registry](registry.md) defines names and authority. The [operation table](native-operations.md) specifies 245 rules. Each
[Darwin declaration](darwin-bindings.md) and [Linux name](linux-bindings.md)
selects one rule before the refinements below. Read a row as a contract
for a typed adapter. A syscall number, a kernel structure or a native
status word must never appear in an ordinary Alunan signature.

To review a call, search for its spelling in the target index, then the
rule in the operation table. For example, Darwin slot 4 selects FsWrite.
Follow the actual writer to distinguish Stdout, FsAppend and NetSend.
For a control call also follow the command declaration. The same spelling
across systems does not establish the same operation. In particular
[Darwin gettid](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/syscalls.master#L433)
returns thread credentials under IdentityRead. Linux
[gettid](https://man7.org/linux/man-pages/man2/gettid.2.html) returns
a thread identifier under ProcessIdentity.

## Constructing a binding

1. Select the target, public API and ABI. Keep the exact kernel spelling,
   target number, conditional branch and source revision for review.
   Darwin sys_ prefixes and nocancel variants can select the same rule.
   A nocancel variant changes cancellation behavior. Never substitute it
   where a cancellation point is part of the promised service.
   Use [Darwin public APIs](darwin.md) and [Linux ABI conventions](https://man7.org/linux/man-pages/man2/syscall.2.html).
   A missing public API yields Unsupported on Darwin. No private fallback.
2. Select the receiver class and scope. Borrow for observation, borrow
   exclusively for progress or mutation, move for consumption. Require
   a separate grant for each object in a pair. FileOrPath takes either
   a qualified handle or a directory and relative name. Neither form
   authorizes the other. Bind ambient identities, namespaces and clocks
   as launcher services. Reject forgeable integer substitutes.
3. Translate native inputs in source order. Replace descriptor numbers,
   ports, process IDs, pointer identities and addresses with qualified
   borrows, owners or checked offsets. Replace a buffer and length with
   one slice, a vector and count with a bounded list of nonoverlapping
   slices for mutable output, and a nullable argument with an option.
   Derive all size fields. Bound sums by the target count type before
   dispatch. Reject unrepresentable flags, lengths, offsets, times and
   alignments. Keep a versioned external record for extensible structs.
   Zero reserved fields and reject unknown mandatory fields.
4. Return Result with the row's success payload. An action without
   output returns Unit. A creator returns a fresh owner. A query returns
   a typed snapshot. A wait returns an event, timeout or interruption.
   A transfer returns checked progress. A transition returns the updated
   state or an explicit terminal outcome. Nonreturning success has type
   Never. Preserve out parameters that the API defines on failure. Never
   read undefined output. Release unpublished resources even on conversion
   failure and retain both errors under [finish](../adr/0018-finish.md).
5. Look up the rule kind in the registry and apply all refinements below.
   Record the resulting effect set in checked source. A compile-time
   choice charges its selected variant. A dynamic choice charges the
   union of possible variants in its declaration. The checked branch
   can pass a narrower handle to a narrower helper. Unknown variants
   fail before dispatch. Aliases never add authority.
6. Classify availability separately from the contract. The first
   milestone admits only the [initial bindings](contracts.md). Future
   ordinary operations become eligible when the target supplies every
   guarantee. Private operations have no source constructor.
   Administrative services require an explicit privileged embedding and
   a separate named grant per action. Deny unknown, private-only,
   unassigned and stub entries. A handle to a privileged object never
   supplies blanket control authority.

## Effect selection

| Selector | Effective requirement |
| --- | --- |
| Read or write an inherited standard stream | Stdin, Stdout or Stderr for that exact service |
| Read a regular file, overwrite or append | FsRead, FsWrite or FsAppend on the matching handle |
| Read or write a pipe | PipeRead or PipeWrite on that end |
| Read or write a connected socket | NetReceive or NetSend on that endpoint |
| Read a counter, timer, watch or signal descriptor | CounterTake, TimerTake, WatchRead or SignalWait |
| Write a counter or respond to a permission event | CounterAdd or WatchRespond |
| Read or write a device | DeviceRead or DeviceWrite for the admitted class |
| Close a returned file or other owner | FsClose for files, otherwise the resource's named release or HandleClose for descriptor owners |
| Open an existing file for read, overwrite or append | FsOpenRead, FsOpenWrite or FsOpenAppend respectively |
| Request creation, exclusive creation or truncation | Add FsCreate for either creation form and FsTruncate for truncation, even if the file happens to be empty |
| Request both read and write | Require both open modes and issue only their intersection with the grant |
| Supply a protected class, guard or extended security attributes | Add ProtectionSelect, GuardChange or the individual label and mode effects |
| Move bytes between endpoints in one operation | Charge both transfer effects. Include FsSeek for an explicit separate seek |
| Change a name across directories | FsRename on both scopes, FsRemove for replacement and both reverse rights for exchange |
| Install a callback or submit a batch | Include every reachable callback and nested request effect, even on a later completion thread |
| Change shared mapping contents | SharedWrite on the mapping. Add FsWrite for a writable shared file mapping |
| Read externally changing memory | SharedRead on the mapping. Add FsRead for a readable file mapping |
| Request an executable mapping or grant execute permission | Add ExecuteMemory on the image domain |
| Transfer a descriptor or port | HandleExport on the sender or HandleImport on the receiver in addition to the message effect |

The access-mode rows replace a generic dispatch rule. Combined actions
accumulate requirements. The table's FsCopy describes the adapter for
an offloaded copy. An ordinary loop needs only the two transfer effects.
A stdout grant routed to a pipe still authorizes Stdout only. A program
that can select an arbitrary pipe must hold PipeWrite instead.

## Read-only shared memory

[std::shared::readShared](../adr/0219-read-only-shared-memory.md)
reads one byte from an existing System V segment. The launcher supplies
three environment variables. Use unsigned decimal numbers and the same
segment identifier `N` in each grant.

| Grant | Authority |
| --- | --- |
| `ALUNAN_SHARED_ATTACH=sysv:N` | Attach the entire segment read-only and detach it on return |
| `ALUNAN_SHARED_INSPECT=sysv:N` | Check the attached segment's size |
| `ALUNAN_SHARED_READ=sysv:N:offset:length` | Read a nonempty range starting at byte `offset` |

For example, with `ALUNAN_SHARED_READ=sysv:42:2:3`, `readShared(0)`
reads segment byte 2. `readShared(2)` reads byte 4. Index 3 or greater
returns `SharedError.Range`. A stop request yields `SharedError.Cancelled`.
Each successful read copies one byte. Consecutive reads can disagree
if another process updates the segment.

A missing or mismatched grant, an inaccessible segment or a range outside
the segment fails launch with status 2. The [fixture](../../tests/library/shared.py)
creates a segment and runs the [reader](../../tests/library/shared.alu).

## Read-only descriptor transfer

For [readTransferred](../adr/0205-read-only-descriptor-transfer.md),
pass an open regular file above the standard streams. For example,
run the [fixture](../../tests/library/descriptor.alu) with descriptor 3
open for reading. The fixture expects the first three bytes to be `abc`.

```sh
target/debug/alunan build tests/library/descriptor.alu -o target/descriptor
printf abc > target/descriptor-input
ALUNAN_HANDLE_EXPORT=fd:3 ALUNAN_HANDLE_IMPORT=fd:3 ALUNAN_HANDLE_READ=fd:3 \
  target/descriptor 3<target/descriptor-input
```

These three grants authorize a single private sender and receiver per
call. The [wrapper](../../src/adr_0071_host_environments/transfer.alu)
requires the socket, message, file, and cleanup effects. No path lookup
or TCP connection occurs.

## Commands, variants and extensions

No declaration accepts an unrestricted command integer. Give each
supported variant a distinct operation identified by target, receiver
class, selector and record version. Declare the input schema, output
schema, selector-specific authority, retained references, cancellation
and failure progress. Check the discriminator before interpreting any
payload. A provider returning an unknown result tag causes BindingError.
A caller requesting an unavailable variant gets Unsupported.

| Family | Required decomposition |
| --- | --- |
| fcntl | Duplicate needs HandleDuplicate. Query flags needs HandleInspect. Changing inheritance needs InheritSet. Changing shared status needs HandleStatusSet and control of aliases. Locks need FsLock. A device flush needs DeviceFlush. |
| ioctl and filesystem controls | Name the driver or filesystem and command. Terminal size query needs TerminalInspect. Setting terminal modes needs TerminalConfigure. A readiness count requires the actual stream grant. No command inherits FsRead merely because it returns bytes. |
| Socket options | Distinguish observation, destructive pending-error retrieval, setting a local option, multicast membership and attachment of an external object. Require the additional group or object grant. |
| Policy, tracing and administration | Separate inspect, change, publish, attach, detach and destroy variants on the named target. A read grant cannot request a side effect through a combined selector. |
| Async submission and shared queues | Check each operation before publication and retain its grant through completion. Do not expose a writable submission ring outside the provider. |
| Process, task and device messages | Validate destination identity, protocol version, message and transferred rights. Use [Mach ownership rules](mach-contracts.md) on Darwin. |

A new selector needs its own contract before admission even if the outer
syscall already appears here. This rule also applies to future OS updates
and installed drivers. These specifications do not enumerate arbitrary
third-party protocols.

## Failure and ownership

Use the [shared error mapping](contracts.md#error-mapping) with the
following additions. Retain the native error domain and code when
available. Establish the operation's failure convention before decoding
a return. A library may return an error number directly, set errno,
return a sentinel also valid on success or deliver a delayed event.

| Outcome | Required representation |
| --- | --- |
| Missing binding, wrong mode or unsupported feature | Unsupported, InvalidGrant or Denied before side effects |
| Overflow, malformed record or unknown input flag | Range or InvalidInput |
| EEXIST, ENOTEMPTY, EBUSY, ESTALE | Exists, NotEmpty, Busy, Stale |
| EINTR, ETIMEDOUT, ECANCELED | Interrupted, TimedOut, Cancelled with known progress |
| EINPROGRESS, EALREADY | Pending or AlreadyPending with a retained operation identity |
| ECONNREFUSED, ECONNRESET, ENOTCONN, EADDRINUSE | Refused, Reset, NotConnected, AddressInUse |
| ENOMEM or exhausted typed resource | Exhausted with resource class |
| Known prefix or committed actions followed by failure | Preserve the count or per-item statuses and remaining owners |
| Unknown commitment | UnknownProgress, quarantine affected resources and prohibit automatic replay |
| Provider violates lengths, identity or state | BindingError and retire the affected provider or grant |

A successful submission can still fail at completion. Preserve both
stages. Keep borrowed inputs stable until the last possible host access.
A timeout or cancellation request alone never establishes that point.
On a failed consuming transition return the original owner when the
provider guarantees it remains live. Otherwise retire or quarantine it.
Close always consumes. Nonconsuming failure preserves the receiver
unless the operation explicitly reports a terminal state.

## Admission tests for every row

For each named entry, exercise one valid call through its rule or prove
that the target refuses it before dispatch. Remove the effect, substitute
a same-shaped foreign grant and use a wrong-mode receiver in separate
negative tests. At each variable-length boundary try zero, the maximum
representable size and one beyond it. Inject one native failure, one
invalid reply and failure during provisional cleanup. Check the exact
owner set and call count. For each selector also try an unknown command,
a known command on the wrong receiver and a more powerful command under
the query-only effect. No negative admission case reaches the provider.

## Selector contracts

These are the complete grant choices for the dispatch rows. Select
only a reviewed typed variant. No raw selector is admitted. Every query
returns a typed snapshot and retains the receiver. Every configuration
change borrows the receiver exclusively and returns Unit or the previous
value specified by its variant. A denial leaves state unchanged. If a
provider cannot prove commitment use UnknownProgress.

| Dispatch | Required grants after selection |
| --- | --- |
| FsOpen | The access modes and additional flags in effect selection |
| ClockRead | WallNow, MonoNow, CpuTime, RemoteTime for an identified remote origin or DisciplineTime for synchronization status |
| HandleControl | HandleDuplicate, HandleInspect, InheritSet, HandleStatusSet, FsLock or DeviceFlush according to the command |
| DeviceCommand | TerminalInspect, TerminalConfigure, DeviceQuery or DeviceConfigure. A transfer also requires DeviceRead or DeviceWrite |
| FsControl | VolumeQuery or VolumeConfigure plus each affected file operation |
| SystemControl | SystemQuery for the old value and SystemSet for the replacement. Require both for an exchange |
| KeyControl | KeyInspect for metadata, KeyRead for content, KeyUpdate for modification, KeyDelegate for a transfer or KeyRevoke for invalidation |
| MessageControl | MessageInspect, MessageConfigure, MessageRemove or a concrete queue operation under its own grant |
| SemaphoreControl | SemaphoreInspect, SemaphoreConfigure, SemaphoreDestroy or the selected semaphore operation |
| SharedControl | SharedInspect, SharedConfigure, SharedDestroy or the selected segment operation |
| WordControl | WordWait, WordWake, WordRequeue, WordLock or WordUnlock. A successful lock creates one release obligation |
| QueueExchange | QueueChange for each modification and QueueWait for retrieval |

Destroy and remove variants invalidate the selected namespace identity
on success. Preserve already acquired references where the host permits
them. A failed operation must identify any partial invalidation. An
unregistered selector, including a new Mach method, has no grant form.
