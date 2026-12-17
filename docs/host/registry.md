# Effect, grant and capability registry

This file defines the complete vocabulary for the proposed host profiles.
Start here to add a permission. Other documents define behavior and
reference these names. An absent row means the operation is unavailable.
The [compiler today](../../src/adr_0001_typed_effects/mod.rs) implements
only a subset. None of these tables turns a proposal into a binding.

## How to read a grant

* An **effect** is what a function declares it can request. Search the
  name in the first column and follow its contract. A declaration gives
  no access to a resource.
* A **grant** is the host's decision to allow one listed operation on
  a particular resource within a scope. Identify the grant by operation,
  capability class, scope and object. The first two columns of each
  Service or Scoped row enumerate the allowed grant forms. This avoids
  inventing a second name for the same permission.
* A **capability** is the service or live value that carries the grant.
  The [class index](#capability-classes) lists every receiver class and
  its permitted uses. No class grants all its listed uses automatically.
  An operation on two objects requires the corresponding grant on
  each, even if they share a scope name.
* **Service** names a launcher or embedding service. **Scoped** requires
  a matching resource or scoped service and normally uses `Effect<S>`.
  **Dispatch** selects a more specific contract and cannot appear as a
  blanket grant. **Private** records a trusted implementation action
  that an application cannot request directly. Neither of the last
  two kinds creates a public grant.
* A typed selector further restricts a row. A new selector that needs
  independent permission must add a row here first. No wildcard driver,
  Mach method, private trap or future syscall inherits permission.
  A direct host request with multiple effects needs all corresponding
  grants. An implementation step inside a service uses the service's
  own trusted authority.

For example, the host may issue AppendDir<Logs> carrying FsOpenAppend.
A successful open returns AppendFile<Logs> with FsAppend and FsClose.
Lending the file lends access to append under the borrower's declared
effects. The lender keeps the close obligation. A sync requires a
separate FsSync grant on the same file. Nothing in that path requires FsCreate.

## Grant lifetime

The host issues an initial service or capability. A successful operation
can derive a child grant only within the parent's policy. A borrowed
capability expires with its loan. A move transfers the same authority.
Closing or revoking a grant ends new uses. A pending request retains
its resources until terminal completion. Reject stale or foreign handles
before dispatch. Check stable facts once at acquisition. Keep runtime
identity only where the host cannot establish it statically.

Use the operation row to answer whether an effect exists. Use the
capability index to answer which grants an object can carry. Concrete
instances, user-defined scope names and handler declarations are open
sets. The registry enumerates their host permission forms.

## Language effects

These rows are separate from host grants. The values in the middle
column follow ordinary ownership and handler rules.

| Effect | Required evidence | Contract |
| --- | --- | --- |
| Alloc<A> | Allocator<A> | [Request storage](../adr/0004-allocation.md) |
| Free<A> | Matching allocator and storage owner | [Return storage](../adr/0028-resource-effects.md) |
| Reset | Exclusive arena | [Reset an arena](../adr/0028-resource-effects.md) |
| Suspend | No capability | [Possible task suspension](../adr/0005-suspension.md) |
| `Foreign<D>` | Resolved dependency D and an environment permitting ambient execution | [Unreviewed native execution](../adr/0090_rust_support/0090-foreign-interfaces.md#unreviewed-execution) |
| Stall | No capability | [Possible nontermination](../adr/0045-termination.md) |
| Abort | No resource grant | [Process termination](../adr/0047-abort.md) |
| Panic | Enclosing recovery boundary where handled | [Panic](../adr/0048-panic-recovery.md) |
| Raise<E> | Matching typed handler where handled | [Raise](../adr/0049-typed-raise.md) |

`Foreign<D>` marks an unreviewed call that can use the process's
ambient authority. It cannot satisfy a host grant. An executable
that uses it cannot claim that these tables bound all native activity.

Bare Alloc and Free quantify over allocator identity. Never is a result
type. It gives no authority. A host exit that ends the process must
also satisfy Abort where [the termination rule](../adr/0047-abort.md)
applies. A user service such as Input, Output or Diagnostics belongs
to its declaring program. Each handler propagates its actual host
effects. Such services and aliases such as LogWriter do not extend
the finite host list. See [typed effects](../adr/0001-typed-effects.md).

[Execution restrictions](../adr/0081-execution-restrictions.md) constrain
what a call can do internally. The proposed `Wait` restriction has no
service operation or grant. A read grant alone says nothing about
whether a particular read can wait.

## Host names

430 entries comprise 19 service effects, 383 scoped effects,
12 dispatch rules and 16 private actions. Contract links identify
semantics, including any refusal. They do not imply target availability.

| Effect or rule | Capability class | Kind | Contract |
| --- | --- | --- | --- |
| `ActivityIds` | ActivityService | Scoped | [Mach](mach-contracts.md#task-inspection-and-vouchers) |
| `ArchitectureControl` | ArchitectureRuntime | Private | [Native](native-operations.md#identity-policy-and-administration) |
| `Arguments` | LaunchArguments | Service | [WASI](wasi-contracts.md#commands-and-standard-handles), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `AsyncCancel` | AsyncContext | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncCreate` | AsyncDomain | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncDestroy` | AsyncOwner | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncRead` | Reader | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncRegister` | AsyncContext | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncStatus` | Request | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncSubmit` | AsyncContext | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncSync` | SyncFile | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncTake` | Request | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncWait` | AsyncContext | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AsyncWrite` | Writer | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `AuditEmit` | AuditSink | Scoped | [Native](native-operations.md#observation-and-diagnostics) |
| `AuditRead` | AuditScope | Scoped | [Native](native-operations.md#observation-and-diagnostics) |
| `AuditSet` | AuditAdmin | Scoped | [Native](native-operations.md#observation-and-diagnostics) |
| `ChannelConfigure` | Channel | Scoped | [Native](native-operations.md#network-and-device-access) |
| `ChannelInspect` | Channel | Scoped | [Native](native-operations.md#network-and-device-access) |
| `ChannelOpen` | ChannelEndpoint | Scoped | [Native](native-operations.md#network-and-device-access) |
| `ChannelSync` | Channel | Scoped | [Native](native-operations.md#network-and-device-access) |
| `ChildWait` | Child | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ClockAdjust` | ClockAdmin | Scoped | [Native](native-operations.md#clocks-randomness-and-timers) |
| `ClockRead` | Clock | Dispatch | [Native](native-operations.md#clocks-randomness-and-timers) |
| `ClockResolution` | Clock | Scoped | [Native](native-operations.md#clocks-randomness-and-timers), [WASI](wasi-contracts.md#clocks-and-randomness), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `ClockSet` | ClockAdmin | Scoped | [Native](native-operations.md#clocks-randomness-and-timers) |
| `ClockSleep` | Clock | Scoped | [Mach](mach-contracts.md#clocks-and-timers) |
| `CoalitionRead` | Coalition | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `CoalitionSet` | CoalitionAdmin | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `CommandRun` | CommandInvocation | Service | [WASI](wasi-contracts.md#commands-and-standard-handles) |
| `CounterAdd` | Counter | Scoped | [Selection](native.md#effect-selection) |
| `CounterCreate` | EventDomain | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `CounterTake` | Counter | Scoped | [Selection](native.md#effect-selection) |
| `CpuTime` | Clock | Service | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `CreationMask` | ProcessContext | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `DebugControl` | DebugTarget | Scoped | [Mach](mach-contracts.md#task-inspection-and-vouchers) |
| `DeviceCommand` | Device | Dispatch | [Native](native-operations.md#network-and-device-access) |
| `DeviceConfigure` | Device | Scoped | [Selection](native.md#selector-contracts), [Registers](../adr/0077-register-access.md#device-effects), [Interrupts](../adr/0078-interrupts-and-concurrency.md#authority-and-effects) |
| `DeviceFlush` | Device | Scoped | [Selection](native.md#commands-variants-and-extensions), [Registers](../adr/0077-register-access.md#device-effects) |
| `DeviceQuery` | Device | Scoped | [Selection](native.md#selector-contracts), [Registers](../adr/0077-register-access.md#device-effects) |
| `DeviceRead` | Device | Scoped | [Selection](native.md#effect-selection), [Registers](../adr/0077-register-access.md#device-effects) |
| `DeviceWrite` | Device | Scoped | [Selection](native.md#effect-selection), [Registers](../adr/0077-register-access.md#device-effects) |
| `DisciplineTime` | Clock | Scoped | [Selection](native.md#selector-contracts) |
| `DyldNotifyPorts` | LoaderView | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `Entropy` | SecureSource | Service | [Initial](contracts.md#operation-list), [Native](native-operations.md#clocks-randomness-and-timers), [WASI](wasi-contracts.md#clocks-and-randomness), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `Environment` | LaunchEnvironment | Service | [WASI](wasi-contracts.md#commands-and-standard-handles), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `EventDma` | Device | Scoped | [Virtual Chip A](../adr/0223-scoped-event-dma.md) |
| `EventSignal` | EventLink | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `EventWait` | EventLink | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `EventsQuery` | Device | Scoped | [Virtual Chip A](../adr/0124-device-loans.md) |
| `Exec` | ImagePolicy | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ExecuteMemory` | ImagePolicy | Scoped | [Selection](native.md#effect-selection) |
| `FaultStream` | MemoryRuntime | Private | [Native](native-operations.md#virtual-memory-and-sharing) |
| `FdAllocate` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdClose` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdFlags` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdRead` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdRenumber` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdRestrict` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdSeek` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdTell` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FdWrite` | LegacyDescriptor | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `FilePortExport` | Shareable | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FilePortImport` | FilePort | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsAdvise` | File | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsAppend` | AppendFile | Scoped | [Initial](contracts.md#operation-list) |
| `FsAttributes` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsCacheInspect` | File | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsCheck` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsClone` | FileAndDirectory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsClose` | Owner | Scoped | [Initial](contracts.md#operation-list), [Native](native-operations.md#files-and-descriptors) |
| `FsControl` | Volume | Dispatch | [Native](native-operations.md#files-and-descriptors) |
| `FsCopy` | ReadWritePair | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsCreate` | Directory | Scoped | [Selection](native.md#effect-selection) |
| `FsExchange` | FilePair | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsExportId` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsFifoCreate` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsFlags` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsInspect` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsLimits` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsLink` | FileAndDirectory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsList` | DirectoryCursor | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsLock` | LockFile | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsMkdir` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsMode` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsNodeCreate` | DeviceDirectory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsOpen` | Directory | Dispatch | [Native](native-operations.md#files-and-descriptors) |
| `FsOpenAppend` | Directory | Scoped | [Initial](contracts.md#operation-list) |
| `FsOpenById` | FileIdentity | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsOpenRead` | Directory | Scoped | [Initial](contracts.md#operation-list) |
| `FsOpenWrite` | Directory | Scoped | [Selection](native.md#effect-selection) |
| `FsOwner` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsPath` | File | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsQuota` | Volume | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsRead` | Reader | Scoped | [Initial](contracts.md#operation-list), [Native](native-operations.md#files-and-descriptors) |
| `FsReadAt` | SeekReader | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsReadLink` | Link | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsRemove` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsRename` | DirectoryPair | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsReserve` | ResizeFile | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsRestore` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsRevoke` | FileAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsRmdir` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsSeek` | Seekable | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsSnapshot` | Volume | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsSymlink` | Directory | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsSync` | SyncFile | Scoped | [Initial](contracts.md#operation-list), [Native](native-operations.md#files-and-descriptors) |
| `FsSyncData` | SyncFile | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsSyncRange` | SyncFile | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsTimes` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsTruncate` | ResizeFile | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsWrite` | Writer | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsWriteAt` | SeekWriter | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsXattrList` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsXattrRead` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsXattrRemove` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `FsXattrWrite` | FileOrPath | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `GuardChange` | GuardedOwner | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `HandleClose` | Descriptor | Scoped | [Selection](native.md#effect-selection) |
| `HandleCloseRange` | HandleTable | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `HandleControl` | Descriptor | Dispatch | [Native](native-operations.md#files-and-descriptors) |
| `HandleDuplicate` | Shareable | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `HandleExport` | Descriptor | Scoped | [Selection](native.md#effect-selection) |
| `HandleImport` | ImportDomain | Scoped | [Selection](native.md#effect-selection) |
| `HandleInspect` | Descriptor | Scoped | [Selection](native.md#commands-variants-and-extensions) |
| `HandleStatusSet` | Descriptor | Scoped | [Selection](native.md#commands-variants-and-extensions) |
| `HashSeed` | SeedSource | Service | [WASI](wasi-contracts.md#clocks-and-randomness) |
| `HeapBoundary` | MemoryRuntime | Private | [Native](native-operations.md#virtual-memory-and-sharing) |
| `HostSelf` | HostService | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `HttpBodyRead` | HttpBody | Scoped | [WASI](wasi-contracts.md#io-resources-in-02) |
| `HttpBodyWrite` | HttpBody | Scoped | [WASI](wasi-contracts.md#io-resources-in-02) |
| `HttpEdit` | HttpObject | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpFields` | HttpFactory | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpFilter` | HttpInvocation | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpForward` | HttpUpstream | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpInspect` | HttpObject | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpMessage` | HttpFactory | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpOptions` | HttpFactory | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpReply` | HttpInvocation | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpSend` | HttpClient | Scoped | [WASI](wasi-contracts.md#http) |
| `HttpServe` | HttpInvocation | Scoped | [WASI](wasi-contracts.md#http) |
| `IdentityRead` | Principal | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `IdentityService` | IdentityAdmin | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `IdentitySet` | IdentityAdmin | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `ImageAttach` | MountAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `InheritSet` | Descriptor | Scoped | [Selection](native.md#commands-variants-and-extensions) |
| `InitialCwd` | LaunchDirectory | Service | [WASI](wasi-contracts.md#commands-and-standard-handles) |
| `InsecureRandom` | InsecureSource | Service | [WASI](wasi-contracts.md#clocks-and-randomness) |
| `IoClassify` | IoError | Scoped | [WASI](wasi-contracts.md#io-resources-in-02) |
| `IoDiagnostic` | IoError | Scoped | [WASI](wasi-contracts.md#io-resources-in-02) |
| `KernelImage` | SystemAdmin | Private | [Native](native-operations.md#identity-policy-and-administration) |
| `KernelProgram` | SystemAdmin | Private | [Native](native-operations.md#identity-policy-and-administration) |
| `KeyControl` | KeyDomain | Dispatch | [Native](native-operations.md#identity-policy-and-administration) |
| `KeyCreate` | KeyDomain | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `KeyDelegate` | KeyDomain | Scoped | [Selection](native.md#selector-contracts) |
| `KeyInspect` | KeyDomain | Scoped | [Selection](native.md#selector-contracts) |
| `KeyRead` | KeyDomain | Scoped | [Selection](native.md#selector-contracts) |
| `KeyRequest` | KeyDomain | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `KeyRevoke` | KeyDomain | Scoped | [Selection](native.md#selector-contracts) |
| `KeyUpdate` | KeyDomain | Scoped | [Selection](native.md#selector-contracts) |
| `LabelRead` | LabeledObject | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `LabelSet` | LabelAdmin | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `LampWrite` | Device | Scoped | [Virtual Chip A](../adr/0124-device-loans.md) |
| `LimitRead` | ProcessScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `LimitSet` | ProcessAdmin | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `LineConfigure` | Device | Scoped | [Virtual Chip A](../adr/0124-device-loans.md) |
| `LoaderMap` | ImageRuntime | Private | [Native](native-operations.md#virtual-memory-and-sharing) |
| `LogControl` | LogAdmin | Scoped | [Native](native-operations.md#observation-and-diagnostics) |
| `LogEmit` | LogSink | Scoped | [Native](native-operations.md#observation-and-diagnostics) |
| `Map` | AddressSpace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MapSeal` | MappingOwner | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MapSync` | SharedMapping | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryAdvice` | Mapping | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryBarrier` | MemoryRuntime | Private | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryControl` | MemoryAdmin | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryFile` | MemoryDomain | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryInheritance` | MappingOwner | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryInspect` | Mapping | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryKeyCreate` | AddressSpace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryKeyRelease` | MemoryKey | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryMigrate` | AddressSpace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryPin` | AddressSpace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryPolicyRead` | AddressSpace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryPolicySet` | AddressSpace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryPressure` | SystemMonitor | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryRelease` | ProcessAdmin | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MemoryUnpin` | AddressSpace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `MessageConfigure` | MessageQueue | Scoped | [Selection](native.md#selector-contracts) |
| `MessageControl` | MessageQueue | Dispatch | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `MessageInspect` | MessageQueue | Scoped | [Selection](native.md#selector-contracts) |
| `MessageNotify` | MessageQueue | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `MessageQueueOpen` | QueueNamespace | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `MessageQueueRemove` | QueueNamespace | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `MessageReceive` | MessageReader | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `MessageRemove` | MessageQueue | Scoped | [Selection](native.md#selector-contracts) |
| `MessageSend` | MessageWriter | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `ModuleChange` | SystemAdmin | Private | [Native](native-operations.md#identity-policy-and-administration) |
| `MonoNow` | MonotonicClock | Service | [Initial](contracts.md#operation-list), [WASI](wasi-contracts.md#clocks-and-randomness), [Snapshot](wasi-contracts.md#historical-snapshot-01), [Mach](mach-contracts.md#clocks-and-timers) |
| `MountConfigure` | MountAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `MountCreate` | MountAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `MountMove` | MountAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `MountPrepare` | MountAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `MountRemove` | MountAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `NamespaceChange` | Namespace | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `NetAccept` | Listener | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetBind` | Socket | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetClose` | TcpStream | Scoped | [Scoped stream](../adr/0083-scoped-streams.md) |
| `NetConnect` | Socket | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetDetach` | Association | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetDisconnect` | Connection | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetListen` | BoundSocket | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetLocal` | Socket | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetPeer` | Connection | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetReceive` | ReceiveEnd | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetSend` | SendEnd | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetShutdown` | Connection | Scoped | [Native](native-operations.md#network-and-device-access) |
| `Network` | InstanceNetwork | Service | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `NetworkPolicyChange` | NetworkAdmin | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetworkPolicyOpen` | NetworkAdmin | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NetworkPolicyQuery` | NetworkAdmin | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NexusCreate` | ChannelAdmin | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NexusDestroy` | ChannelAdmin | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NexusRegister` | ChannelAdmin | Scoped | [Native](native-operations.md#network-and-device-access) |
| `NfsControl` | ServiceAdmin | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `OverrunAck` | Device | Scoped | [Virtual Chip A](../adr/0124-device-loans.md) |
| `PerformanceSample` | Monitor | Scoped | [Native](native-operations.md#observation-and-diagnostics) |
| `PipeCreate` | IpcDomain | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `PipeRead` | PipeReader | Scoped | [Selection](native.md#effect-selection) |
| `PipeWrite` | PipeWriter | Scoped | [Selection](native.md#effect-selection) |
| `PolicyAdd` | PolicyOwner | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `PolicyApply` | ProcessContext | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `PolicyCreate` | PolicyDomain | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `Poll` | Subscription | Scoped | [WASI](wasi-contracts.md#io-resources-in-02), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `PortAllocate` | PortSpace | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortAttributes` | PortRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortConstruct` | PortSpace | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortDestruct` | ReceiveRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortGuard` | ReceiveRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortInsertRight` | PortSpace | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortJoin` | ReceiveRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortLeave` | ReceiveRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortMove` | ReceiveRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortNotify` | PortRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortRefs` | PortRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortRelease` | PortRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortType` | PortSpace | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PortUnguard` | ReceiveRight | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `PrivilegeRead` | Principal | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `PrivilegeSet` | IdentityAdmin | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `ProbeRead` | Device | Scoped | [Virtual Chip A](../adr/0124-device-loans.md) |
| `ProbeWrite` | Device | Scoped | [Virtual Chip A](../adr/0124-device-loans.md) |
| `ProcessClone` | ProcessRuntime | Private | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessControl` | ProcessAdmin | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessDisconnect` | ProcessAdmin | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessExit` | ExitGrant | Service | [Native](native-operations.md#processes-threads-and-signals), [WASI](wasi-contracts.md#commands-and-standard-handles), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `ProcessGroupSet` | ProcessContext | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessHandleImport` | ProcessScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessIdentity` | ProcessScope | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `ProcessInspect` | ProcessScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessOpen` | ProcessScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessRead` | ProcessScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessSignal` | SignalTarget | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `ProcessSuspend` | ProcessAdmin | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessTerminate` | ProcessAdmin | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `ProcessWrite` | ProcessScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `Protect` | MappingOwner | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `ProtectionSelect` | Descriptor | Scoped | [Selection](native.md#effect-selection) |
| `QueueChange` | EventQueue | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `QueueConfigure` | EventAdmin | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `QueueCreate` | EventDomain | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `QueueExchange` | EventQueue | Dispatch | [Native](native-operations.md#asynchronous-work-and-events) |
| `QueueWait` | EventQueue | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `ReadyWait` | WaitSet | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `Remap` | MappingOwner | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `RemoteTime` | Clock | Scoped | [Selection](native.md#selector-contracts) |
| `ReplyPort` | ReplyService | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `Resolve` | Network | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `RootChange` | Namespace | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `RuntimeReturn` | Runtime | Private | [Native](native-operations.md#processes-threads-and-signals) |
| `SchedulerRead` | SchedulingScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SchedulerSet` | SchedulingScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SemaphoreBatch` | SemaphoreSet | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `SemaphoreBroadcast` | Semaphore | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `SemaphoreClose` | SemaphoreOwner | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `SemaphoreConfigure` | SemaphoreSet | Scoped | [Selection](native.md#selector-contracts) |
| `SemaphoreControl` | SemaphoreSet | Dispatch | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `SemaphoreDestroy` | SemaphoreSet | Scoped | [Selection](native.md#selector-contracts) |
| `SemaphoreInspect` | SemaphoreSet | Scoped | [Selection](native.md#selector-contracts) |
| `SemaphoreOpen` | SyncNamespace | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `SemaphorePost` | Semaphore | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `SemaphoreRemove` | SyncNamespace | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `SemaphoreSignal` | Semaphore | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `SemaphoreTimedWait` | Semaphore | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `SemaphoreTimedWaitSignal` | Semaphore | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `SemaphoreWait` | Semaphore | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization), [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `SemaphoreWaitSignal` | Semaphore | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `SemaphoreWake` | Semaphore | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `SharedAttach` | SharedSegment | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `SharedConfigure` | SharedSegment | Scoped | [Selection](native.md#selector-contracts) |
| `SharedControl` | SharedNamespace | Dispatch | [Native](native-operations.md#virtual-memory-and-sharing) |
| `SharedDestroy` | SharedSegment | Scoped | [Selection](native.md#selector-contracts) |
| `SharedDetach` | SharedMapping | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `SharedInspect` | SharedSegment | Scoped | [Selection](native.md#selector-contracts) |
| `SharedOpen` | SharedNamespace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `SharedRead` | SharedMapping | Scoped | [Selection](native.md#effect-selection) |
| `SharedRemove` | SharedNamespace | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `SharedWrite` | SharedMapping | Scoped | [Selection](native.md#effect-selection) |
| `SignalDisposition` | SignalDomain | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SignalMask` | SignalDomain | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SignalPending` | SignalDomain | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SignalSend` | SignalTarget | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SignalStream` | SignalDomain | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SignalWait` | SignalDomain | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SigningPolicy` | ImageAdmin | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `Sleep` | Clock | Scoped | [Native](native-operations.md#clocks-randomness-and-timers) |
| `SocketBind` | Socket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `SocketConfigure` | Socket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `SocketCreate` | Network | Scoped | [Native](native-operations.md#network-and-device-access) |
| `SocketDelegate` | NetworkDelegate | Scoped | [Native](native-operations.md#network-and-device-access) |
| `SocketInspect` | Socket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `SocketOptionRead` | Socket | Scoped | [Native](native-operations.md#network-and-device-access) |
| `SocketOptionSet` | Socket | Scoped | [Native](native-operations.md#network-and-device-access) |
| `SocketPair` | LocalDomain | Scoped | [Native](native-operations.md#network-and-device-access) |
| `SocketReceive` | Socket | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `SocketSend` | Socket | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `SocketShutdown` | Socket | Scoped | [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `Spawn` | SpawnPolicy | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `SpecialReplyPort` | ReplyService | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `Stderr` | ErrorChannel | Service | [WASI](wasi-contracts.md#commands-and-standard-handles) |
| `Stdin` | InputChannel | Service | [Initial](contracts.md#operation-list), [WASI](wasi-contracts.md#commands-and-standard-handles) |
| `Stdout` | OutputChannel | Service | [Initial](contracts.md#operation-list), [WASI](wasi-contracts.md#commands-and-standard-handles) |
| `SwapCompaction` | SystemAdmin | Scoped | [Mach](mach-contracts.md#system-controls-and-device-protocols) |
| `SwapControl` | SystemAdmin | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `SystemControl` | SystemAdmin | Dispatch | [Native](native-operations.md#identity-policy-and-administration) |
| `SystemNameSet` | SystemAdmin | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `SystemQuery` | SystemView | Scoped | [Selection](native.md#selector-contracts) |
| `SystemRead` | SystemView | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `SystemRestart` | SystemAdmin | Scoped | [Native](native-operations.md#identity-policy-and-administration) |
| `SystemSet` | SystemAdmin | Scoped | [Selection](native.md#selector-contracts) |
| `SystemSync` | System | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `TaskControl` | TaskAdmin | Scoped | [Mach](mach-contracts.md#task-inspection-and-vouchers) |
| `TaskName` | TaskInspection | Scoped | [Mach](mach-contracts.md#task-inspection-and-vouchers) |
| `TaskPid` | TaskRight | Scoped | [Mach](mach-contracts.md#task-inspection-and-vouchers) |
| `TaskSelf` | TaskService | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `TcpAccept` | TcpListener | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `TcpConnect` | TcpSocket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `TcpCreate` | Network | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `TcpListen` | TcpSocket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `TcpReceive` | TcpConnection | Scoped | [WASI](wasi-contracts.md#io-resources-in-02) |
| `TcpSend` | TcpConnection | Scoped | [WASI](wasi-contracts.md#io-resources-in-02) |
| `TcpShutdown` | TcpConnection | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `TerminalConfigure` | Terminal | Scoped | [Selection](native.md#commands-variants-and-extensions) |
| `TerminalInfo` | Terminal | Scoped | [WASI](wasi-contracts.md#commands-and-standard-handles) |
| `TerminalInspect` | Terminal | Scoped | [Selection](native.md#commands-variants-and-extensions) |
| `TerminalRevoke` | TerminalAdmin | Scoped | [Native](native-operations.md#network-and-device-access) |
| `ThreadCancel` | ThreadRuntime | Private | [Native](native-operations.md#processes-threads-and-signals) |
| `ThreadExit` | ThreadRuntime | Private | [Native](native-operations.md#processes-threads-and-signals) |
| `ThreadRegistration` | ThreadRuntime | Private | [Native](native-operations.md#processes-threads-and-signals) |
| `ThreadSelf` | ThreadService | Scoped | [Mach](mach-contracts.md#port-rights-and-notifications) |
| `Threads` | WorkerGroup | Service | [Joined workers](../adr/0082-scoped-parallelism.md), [worker input](../adr/0178-worker-buffer.md), [one mutable loan](../adr/0213-mutable-worker-loan.md), [split loan](../adr/0237-split-worker-loan.md), [balanced partitions](../adr/0279-partition-worker-loan.md), [record boundaries](../adr/0285-worker-cuts.md) |
| `ThreadStart` | ThreadRuntime | Private | [Native](native-operations.md#processes-threads-and-signals) |
| `ThreadSwitch` | Scheduler | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `ThreadSync` | ThreadRuntime | Private | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `TimeZone` | Zone | Service | [WASI](wasi-contracts.md#clocks-and-randomness) |
| `Timer` | MonotonicClock | Scoped | [WASI](wasi-contracts.md#clocks-and-randomness) |
| `TimerArm` | Timer | Scoped | [Mach](mach-contracts.md#clocks-and-timers) |
| `TimerArmLeeway` | Timer | Scoped | [Mach](mach-contracts.md#clocks-and-timers) |
| `TimerCancel` | Timer | Scoped | [Mach](mach-contracts.md#clocks-and-timers) |
| `TimerCreate` | TimerDomain | Scoped | [Native](native-operations.md#clocks-randomness-and-timers), [Mach](mach-contracts.md#clocks-and-timers) |
| `TimerDelete` | TimerOwner | Scoped | [Native](native-operations.md#clocks-randomness-and-timers) |
| `TimerDestroy` | Timer | Scoped | [Mach](mach-contracts.md#clocks-and-timers) |
| `TimerRead` | Timer | Scoped | [Native](native-operations.md#clocks-randomness-and-timers) |
| `TimerSet` | Timer | Scoped | [Native](native-operations.md#clocks-randomness-and-timers) |
| `TimerTake` | Timer | Scoped | [Selection](native.md#effect-selection) |
| `TraceControl` | TraceTarget | Scoped | [Native](native-operations.md#observation-and-diagnostics) |
| `UdpAssociate` | UdpSocket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `UdpCreate` | Network | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `UdpReceive` | UdpSocket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `UdpSend` | UdpSocket | Scoped | [WASI](wasi-contracts.md#sockets-and-name-lookup) |
| `Unmap` | MappingOwner | Scoped | [Native](native-operations.md#virtual-memory-and-sharing) |
| `UsageRead` | ProcessScope | Scoped | [Native](native-operations.md#processes-threads-and-signals) |
| `VfsPurge` | Volume | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `VmAllocate` | LocalMap | Scoped | [Mach](mach-contracts.md#virtual-memory) |
| `VmMap` | LocalMap | Scoped | [Mach](mach-contracts.md#virtual-memory) |
| `VmProtect` | VmRegion | Scoped | [Mach](mach-contracts.md#virtual-memory) |
| `VmPurgable` | VmRegion | Scoped | [Mach](mach-contracts.md#virtual-memory) |
| `VmReclaimAccounting` | ReclaimAccount | Scoped | [Mach](mach-contracts.md#virtual-memory) |
| `VmRelease` | VmRegion | Scoped | [Mach](mach-contracts.md#virtual-memory) |
| `VolumeConfigure` | Volume | Scoped | [Selection](native.md#selector-contracts) |
| `VolumeInspect` | Volume | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `VolumeQuery` | Volume | Scoped | [Selection](native.md#selector-contracts) |
| `VolumeSync` | Volume | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `VoucherCreate` | HostService | Scoped | [Mach](mach-contracts.md#task-inspection-and-vouchers) |
| `VoucherRecipe` | Voucher | Scoped | [Mach](mach-contracts.md#task-inspection-and-vouchers) |
| `WaitUntil` | Clock | Scoped | [Mach](mach-contracts.md#clocks-and-timers) |
| `WallNow` | WallClock | Service | [Initial](contracts.md#operation-list), [Native](native-operations.md#clocks-randomness-and-timers), [WASI](wasi-contracts.md#clocks-and-randomness), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiAdvise` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiDirectoryWrite` | WasiDirectory | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiDrop` | WasiOwner | Scoped | [WASI](wasi-contracts.md#rules-for-every-entry) |
| `WasiFileAppend` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#io-resources-in-02) |
| `WasiFileRead` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#io-resources-in-02), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiFileWrite` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#io-resources-in-02), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiIdentity` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#filesystem) |
| `WasiLink` | WasiDirectory | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiList` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiOpen` | WasiDirectory | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiPreopens` | PreopenList | Service | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiReadLink` | WasiDirectory | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiRename` | WasiDirectory | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiResize` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiSetTimes` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiStat` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiSymlink` | WasiDirectory | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WasiSync` | WasiDescriptor | Scoped | [WASI](wasi-contracts.md#filesystem), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `WatchChange` | WatchSource | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `WatchCreate` | WatchDomain | Scoped | [Native](native-operations.md#asynchronous-work-and-events) |
| `WatchRead` | WatchSource | Scoped | [Selection](native.md#effect-selection) |
| `WatchRespond` | WatchSource | Scoped | [Selection](native.md#effect-selection) |
| `WordControl` | SharedWord | Dispatch | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `WordLock` | SharedWord | Scoped | [Selection](native.md#selector-contracts) |
| `WordRequeue` | SharedWordPair | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `WordUnlock` | SharedWord | Scoped | [Selection](native.md#selector-contracts) |
| `WordWait` | SharedWord | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `WordWake` | SharedWord | Scoped | [Native](native-operations.md#pipes-messages-and-synchronization) |
| `WorkQueue` | ThreadRuntime | Private | [Native](native-operations.md#processes-threads-and-signals) |
| `WorkingDirectoryRead` | ProcessContext | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `WorkingDirectorySet` | ProcessContext | Scoped | [Native](native-operations.md#files-and-descriptors) |
| `Yield` | Scheduler | Service | [Native](native-operations.md#processes-threads-and-signals), [Snapshot](wasi-contracts.md#historical-snapshot-01) |
| `YieldDepressed` | Scheduler | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |
| `YieldThread` | Scheduler | Scoped | [Mach](mach-contracts.md#semaphores-and-scheduling) |

## Capability classes

These 176 classes index the same host rows by receiver. A class can
describe a required role, a combination of roles or a concrete resource.
Use the operation contract to determine whether the caller borrows,
mutates or consumes it. Private and dispatch rows appear here solely
for tracing. They cannot be requested as grants.

ReadDir and AppendDir implement the Directory role under their own
open permissions. ReadFile supplies Reader. AppendFile supplies
AppendFile and, with a sync grant, SyncFile. Both owned file types
supply Owner for close. FileOrPath takes a file or a directory and
relative name. Pairs require both constituents. A capability for
one role cannot be cast to another. Named rights, handles and stream
ends in the platform documents are concrete instances of these roles.
The language-only allocator, arena and handler values appear above.

| Class | Registered uses |
| --- | --- |
| ActivityService | ActivityIds |
| AddressSpace | Map, MemoryKeyCreate, MemoryMigrate, MemoryPin, MemoryPolicyRead, MemoryPolicySet, MemoryUnpin |
| AppendFile | FsAppend |
| ArchitectureRuntime | ArchitectureControl |
| Association | NetDetach |
| AsyncContext | AsyncCancel, AsyncRegister, AsyncSubmit, AsyncWait |
| AsyncDomain | AsyncCreate |
| AsyncOwner | AsyncDestroy |
| AuditAdmin | AuditSet |
| AuditScope | AuditRead |
| AuditSink | AuditEmit |
| BoundSocket | NetListen |
| Channel | ChannelConfigure, ChannelInspect, ChannelSync |
| ChannelAdmin | NexusCreate, NexusDestroy, NexusRegister |
| ChannelEndpoint | ChannelOpen |
| Child | ChildWait |
| Clock | ClockRead, ClockResolution, ClockSleep, CpuTime, DisciplineTime, RemoteTime, Sleep, WaitUntil |
| ClockAdmin | ClockAdjust, ClockSet |
| Coalition | CoalitionRead |
| CoalitionAdmin | CoalitionSet |
| CommandInvocation | CommandRun |
| Connection | NetDisconnect, NetPeer, NetShutdown |
| Counter | CounterAdd, CounterTake |
| DebugTarget | DebugControl |
| Descriptor | HandleClose, HandleControl, HandleExport, HandleInspect, HandleStatusSet, InheritSet, ProtectionSelect |
| Device | DeviceCommand, DeviceConfigure, DeviceFlush, DeviceQuery, DeviceRead, DeviceWrite, EventDma, EventsQuery, LampWrite, LineConfigure, OverrunAck, ProbeRead, ProbeWrite |
| DeviceDirectory | FsNodeCreate |
| Directory | FsCheck, FsCreate, FsExportId, FsFifoCreate, FsMkdir, FsOpen, FsOpenAppend, FsOpenRead, FsOpenWrite, FsRemove, FsRestore, FsRmdir, FsSymlink |
| DirectoryCursor | FsList |
| DirectoryPair | FsRename |
| ErrorChannel | Stderr |
| EventAdmin | QueueConfigure |
| EventDomain | CounterCreate, QueueCreate |
| EventLink | EventSignal, EventWait |
| EventQueue | QueueChange, QueueExchange, QueueWait |
| ExitGrant | ProcessExit |
| File | FsAdvise, FsCacheInspect, FsPath |
| FileAdmin | FsRevoke |
| FileAndDirectory | FsClone, FsLink |
| FileIdentity | FsOpenById |
| FileOrPath | FsAttributes, FsFlags, FsInspect, FsLimits, FsMode, FsOwner, FsTimes, FsXattrList, FsXattrRead, FsXattrRemove, FsXattrWrite |
| FilePair | FsExchange |
| FilePort | FilePortImport |
| GuardedOwner | GuardChange |
| HandleTable | HandleCloseRange |
| HostService | HostSelf, VoucherCreate |
| HttpBody | HttpBodyRead, HttpBodyWrite |
| HttpClient | HttpSend |
| HttpFactory | HttpFields, HttpMessage, HttpOptions |
| HttpInvocation | HttpFilter, HttpReply, HttpServe |
| HttpObject | HttpEdit, HttpInspect |
| HttpUpstream | HttpForward |
| IdentityAdmin | IdentityService, IdentitySet, PrivilegeSet |
| ImageAdmin | SigningPolicy |
| ImagePolicy | Exec, ExecuteMemory |
| ImageRuntime | LoaderMap |
| ImportDomain | HandleImport |
| InputChannel | Stdin |
| InsecureSource | InsecureRandom |
| InstanceNetwork | Network |
| IoError | IoClassify, IoDiagnostic |
| IpcDomain | PipeCreate |
| KeyDomain | KeyControl, KeyCreate, KeyDelegate, KeyInspect, KeyRead, KeyRequest, KeyRevoke, KeyUpdate |
| LabelAdmin | LabelSet |
| LabeledObject | LabelRead |
| LaunchArguments | Arguments |
| LaunchDirectory | InitialCwd |
| LaunchEnvironment | Environment |
| LegacyDescriptor | FdAllocate, FdClose, FdFlags, FdRead, FdRenumber, FdRestrict, FdSeek, FdTell, FdWrite |
| Link | FsReadLink |
| Listener | NetAccept |
| TcpStream | NetClose |
| WorkerGroup | Threads |
| LoaderView | DyldNotifyPorts |
| LocalDomain | SocketPair |
| LocalMap | VmAllocate, VmMap |
| LockFile | FsLock |
| LogAdmin | LogControl |
| LogSink | LogEmit |
| Mapping | MemoryAdvice, MemoryInspect |
| MappingOwner | MapSeal, MemoryInheritance, Protect, Remap, Unmap |
| MemoryAdmin | MemoryControl |
| MemoryDomain | MemoryFile |
| MemoryKey | MemoryKeyRelease |
| MemoryRuntime | FaultStream, HeapBoundary, MemoryBarrier |
| MessageQueue | MessageConfigure, MessageControl, MessageInspect, MessageNotify, MessageRemove |
| MessageReader | MessageReceive |
| MessageWriter | MessageSend |
| Monitor | PerformanceSample |
| MonotonicClock | MonoNow, Timer |
| MountAdmin | ImageAttach, MountConfigure, MountCreate, MountMove, MountPrepare, MountRemove |
| Namespace | NamespaceChange, RootChange |
| Network | Resolve, SocketCreate, TcpCreate, UdpCreate |
| NetworkAdmin | NetworkPolicyChange, NetworkPolicyOpen, NetworkPolicyQuery |
| NetworkDelegate | SocketDelegate |
| OutputChannel | Stdout |
| Owner | FsClose |
| PipeReader | PipeRead |
| PipeWriter | PipeWrite |
| PolicyDomain | PolicyCreate |
| PolicyOwner | PolicyAdd |
| PortRight | PortAttributes, PortNotify, PortRefs, PortRelease |
| PortSpace | PortAllocate, PortConstruct, PortInsertRight, PortType |
| PreopenList | WasiPreopens |
| Principal | IdentityRead, PrivilegeRead |
| ProcessAdmin | LimitSet, MemoryRelease, ProcessControl, ProcessDisconnect, ProcessSuspend, ProcessTerminate |
| ProcessContext | CreationMask, PolicyApply, ProcessGroupSet, WorkingDirectoryRead, WorkingDirectorySet |
| ProcessRuntime | ProcessClone |
| ProcessScope | LimitRead, ProcessHandleImport, ProcessIdentity, ProcessInspect, ProcessOpen, ProcessRead, ProcessWrite, UsageRead |
| QueueNamespace | MessageQueueOpen, MessageQueueRemove |
| ReadWritePair | FsCopy |
| Reader | AsyncRead, FsRead |
| ReceiveEnd | NetReceive |
| ReceiveRight | PortDestruct, PortGuard, PortJoin, PortLeave, PortMove, PortUnguard |
| ReclaimAccount | VmReclaimAccounting |
| ReplyService | ReplyPort, SpecialReplyPort |
| Request | AsyncStatus, AsyncTake |
| ResizeFile | FsReserve, FsTruncate |
| Runtime | RuntimeReturn |
| Scheduler | ThreadSwitch, Yield, YieldDepressed, YieldThread |
| SchedulingScope | SchedulerRead, SchedulerSet |
| SecureSource | Entropy |
| SeedSource | HashSeed |
| SeekReader | FsReadAt |
| SeekWriter | FsWriteAt |
| Seekable | FsSeek |
| Semaphore | SemaphoreBroadcast, SemaphorePost, SemaphoreSignal, SemaphoreTimedWait, SemaphoreTimedWaitSignal, SemaphoreWait, SemaphoreWaitSignal, SemaphoreWake |
| SemaphoreOwner | SemaphoreClose |
| SemaphoreSet | SemaphoreBatch, SemaphoreConfigure, SemaphoreControl, SemaphoreDestroy, SemaphoreInspect |
| SendEnd | NetSend |
| ServiceAdmin | NfsControl |
| Shareable | FilePortExport, HandleDuplicate |
| SharedMapping | MapSync, SharedDetach, SharedRead, SharedWrite |
| SharedNamespace | SharedControl, SharedOpen, SharedRemove |
| SharedSegment | SharedAttach, SharedConfigure, SharedDestroy, SharedInspect |
| SharedWord | WordControl, WordLock, WordUnlock, WordWait, WordWake |
| SharedWordPair | WordRequeue |
| SignalDomain | SignalDisposition, SignalMask, SignalPending, SignalStream, SignalWait |
| SignalTarget | ProcessSignal, SignalSend |
| Socket | NetBind, NetConnect, NetLocal, SocketBind, SocketConfigure, SocketInspect, SocketOptionRead, SocketOptionSet, SocketReceive, SocketSend, SocketShutdown |
| SpawnPolicy | Spawn |
| Subscription | Poll |
| SyncFile | AsyncSync, FsSync, FsSyncData, FsSyncRange |
| SyncNamespace | SemaphoreOpen, SemaphoreRemove |
| System | SystemSync |
| SystemAdmin | KernelImage, KernelProgram, ModuleChange, SwapCompaction, SwapControl, SystemControl, SystemNameSet, SystemRestart, SystemSet |
| SystemMonitor | MemoryPressure |
| SystemView | SystemQuery, SystemRead |
| TaskAdmin | TaskControl |
| TaskInspection | TaskName |
| TaskRight | TaskPid |
| TaskService | TaskSelf |
| TcpConnection | TcpReceive, TcpSend, TcpShutdown |
| TcpListener | TcpAccept |
| TcpSocket | TcpConnect, TcpListen |
| Terminal | TerminalConfigure, TerminalInfo, TerminalInspect |
| TerminalAdmin | TerminalRevoke |
| ThreadRuntime | ThreadCancel, ThreadExit, ThreadRegistration, ThreadStart, ThreadSync, WorkQueue |
| ThreadService | ThreadSelf |
| Timer | TimerArm, TimerArmLeeway, TimerCancel, TimerDestroy, TimerRead, TimerSet, TimerTake |
| TimerDomain | TimerCreate |
| TimerOwner | TimerDelete |
| TraceTarget | TraceControl |
| UdpSocket | UdpAssociate, UdpReceive, UdpSend |
| VmRegion | VmProtect, VmPurgable, VmRelease |
| Volume | FsControl, FsQuota, FsSnapshot, VfsPurge, VolumeConfigure, VolumeInspect, VolumeQuery, VolumeSync |
| Voucher | VoucherRecipe |
| WaitSet | ReadyWait |
| WallClock | WallNow |
| WasiDescriptor | WasiAdvise, WasiFileAppend, WasiFileRead, WasiFileWrite, WasiIdentity, WasiList, WasiResize, WasiSetTimes, WasiStat, WasiSync |
| WasiDirectory | WasiDirectoryWrite, WasiLink, WasiOpen, WasiReadLink, WasiRename, WasiSymlink |
| WasiOwner | WasiDrop |
| WatchDomain | WatchCreate |
| WatchSource | WatchChange, WatchRead, WatchRespond |
| Writer | AsyncWrite, FsWrite |
| Zone | TimeZone |

## Change checks

1. Search for the proposed name in this file. Reuse an existing entry
   only if authority, scope, failure and ownership promises agree.
2. Update the host row and its reverse class entry together. Each
   host name occurs once in the forward table and once in the reverse
   index. A class with no uses or a name with no contract is invalid.
3. Check every native rule, selected variant, Mach operation and WASI
   effect against the forward table. Check extra permissions on compound
   operations too. Follow each link back to its contract. Reject any
   public use of a private action or unspecialized dispatch rule.
4. Update target dispositions, positive and denial cases and the counts
   above. Treat a new grant on an existing class as a change to authority.
   The final compiler must reject a binding absent from this registry's
   implemented subset. This documentation change adds no runtime lookup.
