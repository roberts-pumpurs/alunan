# Native operation contracts

Find the exact name in the [Darwin](darwin-bindings.md) or
[Linux](linux-bindings.md) index. The rule column points here.
Read the [binding rules](native.md) for shared input, error, lifetime
and permission requirements. The receiver column names a capability
class. The [registry](registry.md) determines whether a rule names a
service, scoped effect, private action or dispatch. Follow the
[selector contracts](native.md#selector-contracts) for dispatch. A family containing multiple independent
requests never grants them all at once.


## Files and descriptors

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `FsOpen` | Directory | `open`, `openat`, `openat2`, `open_dprotected_np`, `openat_dprotected_np`, `open_extended`, `guarded_open_dprotected_np`, `guarded_open_np`, `creat` | Resolve one name and return an owned handle. Split by access, creation, protection and truncation flags before lookup. |
| `FsOpenById` | FileIdentity | `fhopen`, `open_by_handle_at`, `openbyid_np` | Resolve a host-issued opaque identity on its original volume. Return an owner or Stale. Never derive path authority. |
| `FsExportId` | Directory | `getfh`, `name_to_handle_at` | Return a bounded opaque identity and mount association. Deny conversion to a general open grant. |
| `FsRead` | Reader | `read`, `readv` | Fill consecutive destination prefixes and advance the cursor by the aggregate count. Dispatch by resource kind. |
| `FsReadAt` | SeekReader | `pread`, `pread64`, `preadv`, `preadv2` | Fill at a checked offset without moving the cursor. A current-offset variant requires cursor authority. |
| `FsWrite` | Writer | `write`, `writev`, `guarded_write_np`, `guarded_writev_np` | Accept a prefix and advance by the count. Select append, stream or overwrite from the issued handle. |
| `FsWriteAt` | SeekWriter | `pwrite`, `pwrite64`, `pwritev`, `pwritev2`, `guarded_pwrite_np` | Write at a checked offset. Require a handle with proven offset semantics. Reject conflicting append flags. |
| `FsSeek` | Seekable | `lseek` | Return the resulting nonnegative cursor or an error. Support start, current and end. Data and hole searches require provider support. |
| `FsClose` | Owner | `close`, `guarded_close_np` | Consume exactly one owner even on error. Use the actual resource close effect. |
| `HandleCloseRange` | HandleTable | `close_range` | Apply to a frozen owned set. Invalidate all affected owners on close. A close-on-exec update requires InheritSet instead. |
| `HandleDuplicate` | Shareable | `dup`, `dup2`, `dup3` | Return a fresh owner sharing cursor and status. Replacing a target consumes its owner and requires its close permission. |
| `HandleControl` | Descriptor | `fcntl` | Select a typed query, lock, duplicate, status update or flush. Reject integer commands supplied by ordinary code. |
| `GuardChange` | GuardedOwner | `change_fdguard_np` | Replace the guard token on success. Preserve the previous authority on failure. |
| `FilePortExport` | Shareable | `fileport_makeport` | Issue a send right tied to the descriptor. Charge authority transfer. |
| `FilePortImport` | FilePort | `fileport_makefd` | Validate the received right and return a restricted owner. Close rejected descriptors. |
| `FsSync` | SyncFile | `fsync` | Request file synchronization and return delayed errors without consuming the file. |
| `FsSyncData` | SyncFile | `fdatasync` | Request data and retrieval metadata synchronization. Keep this distinct from full file sync. |
| `FsSyncRange` | SyncFile | `sync_file_range` | Request range writeback or wait. Do not promise durable storage. |
| `VolumeSync` | Volume | `syncfs` | Request writeback for the selected filesystem. Report provider errors. |
| `SystemSync` | System | `sync` | Request global writeback. Return only the completion evidence the provider supplies. |
| `FsTruncate` | ResizeFile | `truncate`, `ftruncate` | Set checked length. Preserve cursor. Extension reads as zeros on regular files. |
| `FsReserve` | ResizeFile | `fallocate` | Reserve a checked extent. Add resize for length change and overwrite for hole punching or zeroing. |
| `FsCopy` | ReadWritePair | `copy_file_range`, `copyfile`, `sendfile`, `splice`, `tee`, `vmsplice` | Charge both endpoints. Return confirmed progress, preserve explicit offsets and account for retained pages. |
| `FsClone` | FileAndDirectory | `clonefileat`, `fclonefileat` | Create a separate destination referencing source contents. Require source read and destination creation. Never substitute a hard link. |
| `FsExchange` | FilePair | `exchangedata` | Exchange contents of two qualified files with write authority over both. Refuse non-atomic emulation. |
| `FsAdvise` | File | `fadvise64`, `readahead` | Submit range hints. A successful hint promises no cache residency. |
| `FsCacheInspect` | File | `cachestat` | Return sampled range counters. Values can change immediately. |
| `FsLock` | LockFile | `flock` | Acquire shared or exclusive lock, convert or release. Return Busy for a failed try. Track aliases to final release. |
| `FsInspect` | FileOrPath | `stat`, `stat64`, `stat64_extended`, `stat_extended`, `lstat`, `lstat64`, `lstat64_extended`, `lstat_extended`, `fstat`, `fstat64`, `fstat_extended`, `fstat64_extended`, `fstatat`, `fstatat64`, `newfstatat`, `statx`, `getattrlist`, `getattrlistat`, `fgetattrlist` | Return a metadata snapshot with valid fields and explicit final-link policy. No later access decision may rely on the snapshot. |
| `FsCheck` | Directory | `access`, `access_extended`, `faccessat`, `faccessat2` | Check requested mode under explicit credentials. Return the observation without minting permission. |
| `FsLimits` | FileOrPath | `pathconf`, `fpathconf` | Return a limit, indeterminate or error. Separate an unlimited value from failure. |
| `FsPath` | File | `fsgetpath`, `fsgetpath_ext` | Return a bounded observed name. A renamed or unlinked object may have no usable name. |
| `FsList` | DirectoryCursor | `getdents`, `getdents64`, `getdirentries`, `getdirentries64`, `getdirentriesattr`, `getattrlistbulk`, `searchfs` | Decode whole entries and an opaque continuation. Charge inspection for attributes. No stable snapshot across mutations. |
| `FsMkdir` | Directory | `mkdir`, `mkdirat`, `mkdir_extended` | Create a directory at a fresh name with bounded mode. Existing name fails. |
| `FsFifoCreate` | Directory | `mkfifo`, `mkfifo_extended`, `mkfifoat` | Create a named pipe. Require separate authority to open its ends. |
| `FsNodeCreate` | DeviceDirectory | `mknod`, `mknodat` | Constrain node kind and device identity. Creation grants no device operations. |
| `FsRemove` | Directory | `unlink`, `unlinkat`, `delete` | Remove a name without following the final link. Directory removal needs FsRmdir. Live handles survive. |
| `FsRmdir` | Directory | `rmdir` | Remove an empty directory or return NotEmpty. |
| `FsRestore` | Directory | `undelete` | Request platform restoration of a removed name. Return Unsupported where absent. |
| `FsRename` | DirectoryPair | `rename`, `renameat`, `renameat2`, `renameatx_np` | Require source removal and destination insertion. Split replacement, exchange and exclusive modes. |
| `FsLink` | FileAndDirectory | `link`, `linkat` | Require source link authority plus destination create. Return a second name for the same object. |
| `FsSymlink` | Directory | `symlink`, `symlinkat` | Store target bytes at a fresh name. The target grants no access. |
| `FsReadLink` | Link | `readlink`, `readlinkat`, `freadlink` | Return link bytes without following. Report possible truncation when the destination fills. |
| `FsMode` | FileOrPath | `chmod`, `chmod_extended`, `fchmod`, `fchmod_extended`, `fchmodat`, `fchmodat2` | Set selected mode or ACL fields. Require explicit permission for privileged bits. |
| `FsOwner` | FileOrPath | `chown`, `fchown`, `fchownat`, `lchown` | Change only requested user and group fields with explicit link policy. |
| `FsFlags` | FileOrPath | `chflags`, `fchflags` | Change only granted file status flags. Reject unsupported bits. |
| `FsTimes` | FileOrPath | `utime`, `utimes`, `futimes`, `futimesat`, `utimensat` | Apply explicit, current or unchanged times per field. Getting a timestamp separately requires WallNow. |
| `FsAttributes` | FileOrPath | `setattrlist`, `setattrlistat`, `fsetattrlist` | Require each attribute's mutation effect and report partial results where provided. |
| `FsXattrRead` | FileOrPath | `getxattr`, `lgetxattr`, `fgetxattr` | Read one allowed namespace and key. Distinguish missing, empty and insufficient space. |
| `FsXattrList` | FileOrPath | `listxattr`, `llistxattr`, `flistxattr` | Return complete allowed names. Reject malformed or truncated lists. |
| `FsXattrWrite` | FileOrPath | `setxattr`, `lsetxattr`, `fsetxattr` | Set one authorized key. Separate create-only and replace-only conditions. |
| `FsXattrRemove` | FileOrPath | `removexattr`, `lremovexattr`, `fremovexattr` | Remove one key. Preserve missing-key errors. |
| `FsRevoke` | FileAdmin | `revoke` | Invalidate access to an object. Future handle calls may fail even when the owner remains live. |
| `FsSnapshot` | Volume | `fs_snapshot` | Split create, remove, list, rename, mount and restore by command. Return a volume-scoped snapshot identity. |
| `FsControl` | Volume | `fsctl`, `ffsctl` | Issue only a reviewed filesystem command with typed request and response. |
| `FsQuota` | Volume | `quotactl`, `quotactl_fd` | Query or change quotas for an authorized principal. Charge a separate mutation effect. |
| `VolumeInspect` | Volume | `statfs`, `statfs64`, `fstatfs`, `fstatfs64`, `getfsstat`, `getfsstat64`, `statmount`, `listmount`, `ustat`, `sysfs` | Return scoped capacity, format or mount topology. Filter visible mounts and detect short output. |
| `MountCreate` | MountAdmin | `mount`, `fmount`, `fsmount` | Attach a filesystem or return a detached mount owner. Require both the source and attachment point when publishing. |
| `MountRemove` | MountAdmin | `unmount`, `umount2`, `funmount` | Detach a selected mount. Distinguish busy, lazy and forced removal. |
| `MountPrepare` | MountAdmin | `fsopen`, `fspick`, `open_tree` | Obtain a context or tree owner. A clone is detached until publication. |
| `MountConfigure` | MountAdmin | `fsconfig`, `mount_setattr` | Validate each option and move a context to the requested phase only on success. |
| `MountMove` | MountAdmin | `move_mount` | Require both attachment points and return the new mount association. |
| `RootChange` | Namespace | `chroot`, `pivot_root` | Replace root for the selected environment. Revalidate ambient paths and inherited handles separately. |
| `ImageAttach` | MountAdmin | `graftdmg`, `ungraftdmg` | Attach or remove an authorized image. Carry mount creation or removal authority. |
| `NfsControl` | ServiceAdmin | `nfssvc` | Restrict operations to a reviewed server command and export scope. |
| `VfsPurge` | Volume | `vfs_purge` | Request cache purge for the authorized scope. Report rejection without promising any future cache state. |
| `WorkingDirectoryRead` | ProcessContext | `getcwd` | Return the current name or an unresolvable-directory error. |
| `WorkingDirectorySet` | ProcessContext | `chdir`, `fchdir`, `__pthread_chdir`, `__pthread_fchdir` | Bind an authorized directory to process or thread scope. Keep those scopes distinct. |
| `CreationMask` | ProcessContext | `umask`, `umask_extended` | Replace the creation mask and return prior state where available. Serialize changes with file creation. |

## Network and device access

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `SocketCreate` | Network | `socket` | Choose an authorized family, kind and protocol. Return an unbound owner. Raw protocols require separate platform authority. |
| `SocketPair` | LocalDomain | `socketpair` | Create two connected owners together. On failure expose neither. |
| `SocketDelegate` | NetworkDelegate | `socket_delegate` | Create a socket for an authorized principal. Account for identity delegation separately. |
| `NetBind` | Socket | `bind` | Bind to a permitted local address and port. Resolve ephemeral assignments through a local-address query. |
| `NetListen` | BoundSocket | `listen` | Enter passive mode with bounded backlog. A request to change backlog preserves the listener. |
| `NetAccept` | Listener | `accept`, `accept4` | Return a connected owner and validated peer identity. Keep listener available on failure. |
| `NetConnect` | Socket | `connect`, `connectx` | Start a connection to an authorized peer. A pending result requires completion validation. Charge any initial payload as NetSend. |
| `NetDisconnect` | Connection | `disconnectx` | End the identified association. Reject stale connection identities. |
| `NetDetach` | Association | `peeloff` | Move a selected association to its own descriptor. Do not retain duplicate ownership. |
| `NetSend` | SendEnd | `sendto`, `sendmsg`, `sendmsg_x`, `sendmmsg` | Send to a permitted destination. Return byte or complete-message progress. Require transfer rights for ancillary handles. |
| `NetReceive` | ReceiveEnd | `recvfrom`, `recvmsg`, `recvmsg_x`, `recvmmsg` | Return initialized bytes, source and truncation flags. Validate control messages before exposing any handles. |
| `NetShutdown` | Connection | `shutdown` | Disable read, write or both directions. Keep a close obligation after shutdown. |
| `NetLocal` | Socket | `getsockname` | Return the current bound address including assigned port. |
| `NetPeer` | Connection | `getpeername` | Return the connected peer address or NotConnected. |
| `SocketOptionRead` | Socket | `getsockopt` | Read one typed option. A destructive error read requires exclusive access. |
| `SocketOptionSet` | Socket | `setsockopt` | Set an authorized option and reject incompatible socket states. |
| `NetworkPolicyOpen` | NetworkAdmin | `necp_open`, `necp_session_open` | Issue a scoped policy session owner with explicit release. |
| `NetworkPolicyQuery` | NetworkAdmin | `necp_match_policy`, `net_qos_guideline` | Query authorized flow or quality policy and return a bounded result. |
| `NetworkPolicyChange` | NetworkAdmin | `necp_client_action`, `necp_session_action`, `netagent_trigger`, `tracker_action` | Dispatch one authorized policy action. Separate observations, registration and activation. |
| `NexusCreate` | ChannelAdmin | `__nexus_create`, `__nexus_open` | Issue an endpoint or controller owner with bounded peer scope. |
| `NexusRegister` | ChannelAdmin | `__nexus_register`, `__nexus_deregister` | Add or remove one provider registration. Invalidate removed identities. |
| `NexusDestroy` | ChannelAdmin | `__nexus_destroy` | Retire the selected nexus and reject further use. |
| `ChannelOpen` | ChannelEndpoint | `__channel_open` | Issue an owned channel bound to an authorized endpoint. |
| `ChannelInspect` | Channel | `__channel_get_info`, `__channel_get_opt`, `__nexus_get_opt` | Return typed configuration for the selected channel or controller. |
| `ChannelConfigure` | Channel | `__channel_set_opt`, `__nexus_set_opt` | Apply one validated option to the matching channel or controller. |
| `ChannelSync` | Channel | `__channel_sync` | Publish or receive ring progress. Require the direction's payload effects and stable shared storage. |
| `DeviceCommand` | Device | `ioctl` | Require a named command on a specific device class. Its direction determines the valid input and output buffers. |
| `TerminalRevoke` | TerminalAdmin | `vhangup` | Revoke existing terminal access. Report loss of access on later operations. |

## Asynchronous work and events

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `ReadyWait` | WaitSet | `poll`, `ppoll`, `select`, `pselect`, `pselect6` | Return ready interests, timeout or interruption. A temporary signal mask requires SignalMask. |
| `QueueCreate` | EventDomain | `kqueue`, `guarded_kqueue_np`, `epoll_create`, `epoll_create1` | Return an empty owned event queue. A guarded queue retains its guard. |
| `QueueChange` | EventQueue | `epoll_ctl` | Add, replace or remove a typed interest. Retain the associated object identity through delivery. |
| `QueueWait` | EventQueue | `epoll_wait`, `epoll_pwait`, `epoll_pwait2` | Return a bounded event list. Signal-mask variants also require SignalMask. |
| `QueueExchange` | EventQueue | `kevent`, `kevent64`, `kevent_id`, `kevent_qos` | Charge each registration change and wait separately. Preserve per-change errors even when other changes succeed. |
| `QueueConfigure` | EventAdmin | `kqueue_workloop_ctl` | Select a typed workloop operation and track creation and retirement by identity. |
| `CounterCreate` | EventDomain | `eventfd`, `eventfd2` | Return an owned counter. Reads consume counts and writes add counts. Distinguish semaphore mode. |
| `WatchCreate` | WatchDomain | `inotify_init`, `inotify_init1`, `fanotify_init` | Return an event source constrained to approved object classes. Permission decisions require separate authority. |
| `WatchChange` | WatchSource | `inotify_add_watch`, `inotify_rm_watch`, `fanotify_mark` | Add, remove or replace a watch within scope. Treat overflow as loss of history. |
| `AsyncCreate` | AsyncDomain | `io_setup`, `io_uring_setup` | Create a bounded submission context. Own all mapped rings until shutdown. |
| `AsyncRegister` | AsyncContext | `io_uring_register` | Register or release stable buffers and resources. Keep borrows until successful deregistration and terminal completion. |
| `AsyncSubmit` | AsyncContext | `io_submit`, `lio_listio`, `io_uring_enter` | Charge every submitted request, including linked operations. Report accepted prefix or individual status. An enter that waits also requires AsyncWait. |
| `AsyncRead` | Reader | `aio_read` | Submit a read under the source effect. Retain exclusive destination access until completion. |
| `AsyncWrite` | Writer | `aio_write` | Submit a write under the destination effect. Retain immutable source access until completion. |
| `AsyncSync` | SyncFile | `aio_fsync` | Queue a synchronization request with its own completion and FsSync. |
| `AsyncWait` | AsyncContext | `io_getevents`, `io_pgetevents`, `aio_suspend` | Wait for a bounded set. Distinguish notifications from consumed completion records. |
| `AsyncStatus` | Request | `aio_error` | Return Pending or terminal status. Leave completion ownership intact. |
| `AsyncTake` | Request | `aio_return` | Consume a completed request once and return the operation result. |
| `AsyncCancel` | AsyncContext | `io_cancel`, `aio_cancel` | Request cancellation. Only terminal evidence releases outstanding borrows. |
| `AsyncDestroy` | AsyncOwner | `io_destroy` | Drain terminal results and retire the context. Refuse destruction with unsafe outstanding references. |

## Pipes, messages and synchronization

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `PipeCreate` | IpcDomain | `pipe`, `pipe2` | Return a read owner and a write owner. EOF follows drain and closure of all write ends. |
| `MessageQueueOpen` | QueueNamespace | `msgget`, `mq_open` | Open or exclusively create a bounded named queue. Distinguish a kernel identifier from a descriptor owner. |
| `MessageQueueRemove` | QueueNamespace | `mq_unlink` | Remove the name. Retain existing open owners. |
| `MessageSend` | MessageWriter | `msgsnd`, `mq_timedsend` | Send a complete bounded message with type or priority. Timeout reports no enqueue on confirmed failure. |
| `MessageReceive` | MessageReader | `msgrcv`, `mq_timedreceive` | Return one selected message and metadata. Truncation must be explicit. |
| `MessageNotify` | MessageQueue | `mq_notify` | Install or cancel a notification. Retain the delivery target until removal or delivery. |
| `MessageControl` | MessageQueue | `msgctl`, `msgsys`, `mq_getsetattr` | Split attribute read, update, removal and multiplexed send or receive. Check every nested request. |
| `SemaphoreOpen` | SyncNamespace | `sem_open`, `semget` | Open or create a scoped semaphore or set. Distinguish close from name removal. |
| `SemaphoreClose` | SemaphoreOwner | `sem_close` | Consume the local semaphore owner only. |
| `SemaphoreRemove` | SyncNamespace | `sem_unlink` | Unlink the name without invalidating existing owners. |
| `SemaphoreWait` | Semaphore | `sem_wait`, `sem_trywait`, `__semwait_signal` | Decrement on acquisition. A combined signal requires SemaphorePost too. Distinguish Busy and timeout. |
| `SemaphorePost` | Semaphore | `sem_post` | Increment once or return overflow. No wake order guarantee. |
| `SemaphoreBatch` | SemaphoreSet | `semop`, `semtimedop` | Validate the entire operation list. Charge waits and posts and return timeout distinctly. |
| `SemaphoreControl` | SemaphoreSet | `semctl`, `semsys` | Split inspection, changes, removal and delegated set operations. Reject unknown selectors. |
| `WordWait` | SharedWord | `futex_wait`, `futex_waitv`, `ulock_wait`, `ulock_wait2` | Compare and suspend on stable words. Return mismatch, wake, timeout or interruption. Recheck the predicate. |
| `WordWake` | SharedWord | `futex_wake`, `ulock_wake` | Wake eligible waiters. Report a count only when supplied. |
| `WordRequeue` | SharedWordPair | `futex_requeue` | Require authority over source and destination queues. Keep both word addresses stable. |
| `WordControl` | SharedWord | `futex` | Select wait, wake, requeue or an explicit locking protocol. Reject unknown operation and clock flags. |
| `EventSignal` | EventLink | `mach_eventlink_signal` | Advance the event count and report the host result. |
| `EventWait` | EventLink | `mach_eventlink_wait_until`, `mach_eventlink_signal_wait_until` | Wait for the specified count or deadline. Combined calls require EventSignal. |
| `ThreadSync` | ThreadRuntime | `psynch_cvbroad`, `psynch_cvclrprepost`, `psynch_cvsignal`, `psynch_cvwait`, `psynch_mutexdrop`, `psynch_mutexwait`, `psynch_rw_downgrade`, `psynch_rw_longrdlock`, `psynch_rw_rdlock`, `psynch_rw_unlock`, `psynch_rw_unlock2`, `psynch_rw_upgrade`, `psynch_rw_wrlock`, `psynch_rw_yieldwrlock` | Bind each runtime action to one synchronization object and generation. No raw application entry. |

## Clocks, randomness and timers

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `WallNow` | WallClock | `time`, `gettimeofday` | Return checked Unix time with the source resolution. Never infer elapsed time. |
| `ClockRead` | Clock | `clock_gettime`, `__mach_bridge_remote_time`, `ntp_gettime` | Select WallNow, MonoNow or a named CPU, remote or discipline clock. Preserve origin and uncertainty. |
| `ClockResolution` | Clock | `clock_getres` | Return the selected clock's granularity. This grants no timestamp read. |
| `ClockSet` | ClockAdmin | `clock_settime`, `settimeofday` | Change only an authorized mutable clock. Do not reorder readings after a backward step. |
| `ClockAdjust` | ClockAdmin | `adjtime`, `adjtimex`, `clock_adjtime`, `ntp_adjtime` | Split status query from adjustment. Return the available previous adjustment or synchronization status. |
| `Entropy` | SecureSource | `getrandom`, `getentropy` | Fill from the secure source. Extra flags require a separate supported source contract. |
| `Sleep` | Clock | `nanosleep`, `clock_nanosleep` | Distinguish relative duration and absolute deadline. Return interruption with remaining duration where available. |
| `TimerCreate` | TimerDomain | `timer_create`, `timerfd_create` | Issue a timer owner associated with one clock and delivery mechanism. |
| `TimerSet` | Timer | `timer_settime`, `timerfd_settime`, `setitimer`, `alarm` | Arm, replace or disarm. Return previous settings when provided. Include signal delivery authority for process timers. |
| `TimerRead` | Timer | `timer_gettime`, `timerfd_gettime`, `timer_getoverrun`, `getitimer` | Report remaining interval or overruns without consuming the timer. |
| `TimerDelete` | TimerOwner | `timer_delete` | Consume the timer. Previously queued notifications may remain. |

## Processes, threads and signals

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `Spawn` | SpawnPolicy | `posix_spawn` | Validate executable, arguments, environment and descriptor actions. Return a child owner or startup error. |
| `ProcessClone` | ProcessRuntime | `fork`, `vfork`, `clone`, `clone3` | Require Spawn or ThreadStart according to sharing. Restrict raw continuations to the runtime. Never copy linear owners into two live programs. |
| `Exec` | ImagePolicy | `execve`, `execveat`, `__mac_execve` | Replace the image. Success has no return. Validate inheritance and security labels before commitment. |
| `ProcessExit` | ExitGrant | `exit`, `exit_group` | Terminate the selected execution unit. Linux thread exit differs from process exit. Never promise cleanup after success. |
| `ChildWait` | Child | `wait4`, `waitid` | Return still running, stopped, continued or terminal status and requested usage. Reap once unless observation-only. |
| `ProcessOpen` | ProcessScope | `pidfd_open` | Return a stable process handle. A numeric PID alone grants no control. |
| `ProcessHandleImport` | ProcessScope | `pidfd_getfd` | Require explicit handle import and validate the resulting authority and aliases. |
| `ProcessInspect` | ProcessScope | `proc_info`, `proc_info_extended_id`, `kcmp`, `task_inspect_for_pid`, `task_read_for_pid` | Return scoped information or a restricted task right. Separate task read from inspection. |
| `ProcessRead` | ProcessScope | `process_vm_readv` | Copy authorized foreign data into owned storage. Return a bounded count without promising a consistent snapshot. |
| `ProcessWrite` | ProcessScope | `process_vm_writev` | Require separate mutation authority. Preserve partial progress and prohibit replay. |
| `ProcessControl` | ProcessAdmin | `prctl`, `process_policy`, `proc_uuid_policy`, `setprivexec`, `personality` | Admit a typed query or transition on the named process. Revalidate grants affected by the transition. |
| `ProcessSuspend` | ProcessAdmin | `pid_suspend`, `pid_resume`, `pid_hibernate` | Suspend, resume or hibernate only the named process. Preserve target identity through the transition. |
| `ProcessDisconnect` | ProcessAdmin | `pid_shutdown_sockets` | Authorize affected connections and directions before requesting shutdown. |
| `ProcessGroupSet` | ProcessContext | `setpgid`, `setsid` | Join or create an authorized group or session. Return a new identity where supplied. |
| `SignalSend` | SignalTarget | `kill`, `tkill`, `tgkill`, `pidfd_send_signal`, `rt_sigqueueinfo`, `rt_tgsigqueueinfo`, `__pthread_kill` | Bind the exact target set and signal. Permission probes need a query grant. Acceptance does not imply handling. |
| `SignalDisposition` | SignalDomain | `sigaction`, `rt_sigaction`, `sigaltstack` | Install, inspect or restore a disposition or stack. Retain callback and stack obligations while active. |
| `SignalMask` | SignalDomain | `sigprocmask`, `rt_sigprocmask`, `__pthread_sigmask`, `__disable_threadsignal` | Change only the selected thread mask. Preserve prior mask for restoration. |
| `SignalPending` | SignalDomain | `sigpending`, `rt_sigpending` | Return the pending set without consuming it. |
| `SignalWait` | SignalDomain | `pause`, `sigsuspend`, `rt_sigsuspend`, `rt_sigtimedwait`, `__sigwait` | Wait for authorized signals. Distinguish consumption, handler interruption and timeout. Temporary masks need SignalMask. |
| `SignalStream` | SignalDomain | `signalfd`, `signalfd4` | Create or update a signal reader. Reading consumes whole pending records. |
| `RuntimeReturn` | Runtime | `sigreturn`, `rt_sigreturn`, `restart_syscall`, `uretprobe`, `crossarch_trap` | Runtime continuation only. No ordinary caller can construct the saved context. |
| `ProcessTerminate` | ProcessAdmin | `abort_with_payload`, `terminate_with_payload`, `panic_with_data` | Distinguish self abort from external termination and privileged fatal reports. No automatic application binding. |
| `ThreadStart` | ThreadRuntime | `bsdthread_create` | Start one runtime-managed thread with an explicit capture set and join or detach obligation. |
| `ThreadExit` | ThreadRuntime | `bsdthread_terminate` | Terminate only the calling thread and preserve the join result. |
| `ThreadRegistration` | ThreadRuntime | `bsdthread_register`, `bsdthread_ctl`, `set_tid_address`, `set_robust_list`, `get_robust_list`, `rseq` | Register or query per-thread runtime state. Pin referenced memory until deregistration or thread exit. |
| `ThreadCancel` | ThreadRuntime | `__pthread_canceled`, `__pthread_markcancel` | Query or request cancellation. Keep cleanup obligations until terminal confirmation. |
| `WorkQueue` | ThreadRuntime | `workq_open`, `workq_kernreturn`, `work_interval_ctl` | Restrict scheduler callbacks and work interval updates to the runtime. Propagate submitted task effects. |
| `SchedulerRead` | SchedulingScope | `getpriority`, `ioprio_get`, `sched_get_priority_max`, `sched_get_priority_min`, `sched_getaffinity`, `sched_getattr`, `sched_getparam`, `sched_getscheduler`, `sched_rr_get_interval`, `getcpu` | Return a sampled CPU, affinity, priority or policy value. Check target visibility. |
| `SchedulerSet` | SchedulingScope | `setpriority`, `ioprio_set`, `sched_setaffinity`, `sched_setattr`, `sched_setparam`, `sched_setscheduler`, `iopolicysys`, `sfi_ctl`, `sfi_pidctl` | Validate target, resource budget and policy range. Return the new status or refusal. |
| `Yield` | Scheduler | `sched_yield` | Offer a scheduling opportunity. No progress or fairness guarantee. |
| `UsageRead` | ProcessScope | `getrusage`, `times`, `thread_selfcounts`, `thread_selfusage` | Return accounting values with explicit unit and scope. |
| `LimitRead` | ProcessScope | `getrlimit`, `getdtablesize` | Return the current soft and hard limits or descriptor bound. Preserve infinity. |
| `LimitSet` | ProcessAdmin | `setrlimit`, `prlimit64`, `proc_rlimit_control` | Change the selected limit. Charge LimitRead for queries and previous values. |
| `CoalitionRead` | Coalition | `coalition_info`, `coalition_ledger`, `coalition_policy_get`, `ledger` | Return group accounting or policy data. Any management subcommand requires CoalitionSet. |
| `CoalitionSet` | CoalitionAdmin | `coalition`, `coalition_policy_set` | Create, retire or change policy for an authorized process group. |

## Virtual memory and sharing

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `HeapBoundary` | MemoryRuntime | `brk` | Runtime allocator only. Verify the resulting break and account for application allocation separately. |
| `Map` | AddressSpace | `mmap` | Return a page-range owner with sharing, source and protections fixed by the grant. Reject overlap with live loans. |
| `Unmap` | MappingOwner | `munmap` | Consume an unborrowed range. Return residual range owners after a successful partial removal. |
| `Remap` | MappingOwner | `mremap`, `remap_file_pages` | Validate source and destination ranges. Replace affected owners only when relocation succeeds. |
| `Protect` | MappingOwner | `mprotect`, `pkey_mprotect` | Require an exclusive range and allowed protection transition. Executability needs separate authority. |
| `MapSeal` | MappingOwner | `mseal` | Permanently restrict changes to a range. Require a lifetime compatible with loss of unmap. |
| `MemoryKeyCreate` | AddressSpace | `pkey_alloc` | Issue a protection-key owner and track attached mappings. |
| `MemoryKeyRelease` | MemoryKey | `pkey_free` | Refuse release while mappings still depend on the key. |
| `MapSync` | SharedMapping | `msync` | Request writeback or invalidation for a checked range. Distinguish asynchronous submission from completion. |
| `MemoryAdvice` | Mapping | `madvise`, `process_madvise` | Validate the advice kind. Discard requires mutation authority and a foreign target needs ProcessControl. |
| `MemoryRelease` | ProcessAdmin | `process_mrelease` | Request reclamation for the selected exiting process. A request does not prove a byte count. |
| `MemoryInspect` | Mapping | `mincore` | Return sampled page residency for a validated range. |
| `MemoryPin` | AddressSpace | `mlock`, `mlock2`, `mlockall` | Track the locked range or process policy. Check the resource limit before promising pinned storage. |
| `MemoryUnpin` | AddressSpace | `munlock`, `munlockall` | Release authorized locks without invalidating the mapping. |
| `MemoryInheritance` | MappingOwner | `minherit` | Set a permitted inheritance policy and recheck it at process creation. |
| `MemoryBarrier` | MemoryRuntime | `membarrier` | Select a supported synchronization scope. Keep language-level data race checks. |
| `MemoryPolicyRead` | AddressSpace | `get_mempolicy` | Return an allowed placement policy and bounded node set. |
| `MemoryPolicySet` | AddressSpace | `set_mempolicy`, `set_mempolicy_home_node`, `mbind` | Apply a placement policy to a thread or checked range. |
| `MemoryMigrate` | AddressSpace | `migrate_pages`, `move_pages` | Return per-page status or residual count. A query-only variant uses MemoryPolicyRead. |
| `MemoryPressure` | SystemMonitor | `memorystatus_available_memory`, `memorystatus_get_level`, `vm_pressure_monitor` | Observe pressure or wait for a threshold. A reading grants no allocation. |
| `MemoryControl` | MemoryAdmin | `memorystatus_control` | Select a typed pressure or limit command with explicit target scope. |
| `MemoryFile` | MemoryDomain | `memfd_create`, `memfd_secret` | Issue an owned anonymous backing handle. Enforce secrecy and sealing restrictions on export. |
| `FaultStream` | MemoryRuntime | `userfaultfd` | Issue a fault notification owner. Require separate authority to register ranges and resolve faults. |
| `LoaderMap` | ImageRuntime | `map_shadow_stack`, `map_with_linking_np`, `mremap_encrypted`, `shared_region_check_np`, `shared_region_map_and_slide_2_np` | Loader-only inspection or mapping. Require validated images and explicit executable-memory authority for publication. |
| `SharedOpen` | SharedNamespace | `shm_open`, `shmget` | Open or create named shared storage. Return a handle or scoped segment identity. |
| `SharedRemove` | SharedNamespace | `shm_unlink` | Remove a name. Existing attachments retain independent lifetimes. |
| `SharedAttach` | SharedSegment | `shmat` | Return a shared mapping with explicit read and write authority. |
| `SharedDetach` | SharedMapping | `shmdt` | Consume one attachment after outstanding shared accesses finish. |
| `SharedControl` | SharedNamespace | `shmctl`, `shmsys` | Split inspection, permission change, attachment and removal by selector. |
| `SwapControl` | SystemAdmin | `swapon`, `swapoff` | Add or remove an authorized backing store. Report busy or refusal without assuming a transition. |

## Identity, policy and administration

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `IdentityRead` | Principal | `getuid`, `geteuid`, `getresuid`, `getgid`, `getegid`, `getresgid`, `getgroups`, `getlogin`, Darwin `gettid`, `getsgroups`, `getwgroups`, `issetugid` | Return selected principal attributes. Separate real, effective, saved and supplementary identities. |
| `ProcessIdentity` | ProcessScope | `getpid`, `getppid`, `getpgid`, `getpgrp`, `getsid`, Linux `gettid`, `thread_selfid` | Return the selected process, group, session or thread identifier. Never turn a sampled identity into authority. |
| `IdentitySet` | IdentityAdmin | `setuid`, `seteuid`, `setgid`, `setegid`, `setfsuid`, `setfsgid`, `setgroups`, `initgroups`, `setlogin`, `setregid`, `setresgid`, `setresuid`, `setreuid`, `setsgroups`, `setwgroups`, `settid`, `settid_with_pid` | Apply a checked identity transition. Confirm resulting credentials before relying on them. Refresh affected grants. |
| `IdentityService` | IdentityAdmin | `identitysvc`, `persona` | Split directory queries from persona creation, adoption and retirement. |
| `PrivilegeRead` | Principal | `capget`, `lsm_get_self_attr`, `lsm_list_modules` | Return versioned privilege sets or security attributes visible to the caller. |
| `PrivilegeSet` | IdentityAdmin | `capset`, `lsm_set_self_attr` | Change only named privileges or attributes within the supplied delegation. |
| `LabelRead` | LabeledObject | `__mac_get_fd`, `__mac_get_file`, `__mac_get_link`, `__mac_get_mount`, `__mac_get_pid`, `__mac_get_proc`, `__mac_getfsstat` | Read approved label fields on the exact object with the requested link policy. |
| `LabelSet` | LabelAdmin | `__mac_set_fd`, `__mac_set_file`, `__mac_set_link`, `__mac_set_proc`, `__mac_mount`, `__mac_syscall` | Require explicit label mutation or named policy action. A mount also requires MountCreate. |
| `SigningPolicy` | ImageAdmin | `csops`, `csops_audittoken`, `csrctl` | Distinguish signature status queries from privileged policy changes. Scope by validated image identity. |
| `PolicyCreate` | PolicyDomain | `landlock_create_ruleset` | Return a ruleset owner or a supported-version result. Reject unsupported mandatory rights. |
| `PolicyAdd` | PolicyOwner | `landlock_add_rule` | Add a checked rule within the ruleset's declared scope. |
| `PolicyApply` | ProcessContext | `landlock_restrict_self`, `seccomp`, `debug_syscall_reject`, `debug_syscall_reject_config` | Apply a reviewed restriction to the declared execution scope. Separate queries and listener creation. No implicit reversal. |
| `NamespaceChange` | Namespace | `setns`, `unshare` | Enter or split only authorized namespaces. Revalidate path, process and network grants. |
| `KeyCreate` | KeyDomain | `add_key` | Create or update an approved key and return an opaque identity. Require update permission on replacement. |
| `KeyRequest` | KeyDomain | `request_key` | Resolve a key. Require explicit provider activation authority if lookup can invoke a helper. |
| `KeyControl` | KeyDomain | `keyctl` | Separate inspect, read, change, delegate and revoke. No unrestricted command numbers. |
| `SystemRead` | SystemView | `uname`, `sysinfo`, `gethostuuid` | Return approved system fields. Stable machine identity requires a distinct grant. |
| `SystemNameSet` | SystemAdmin | `sethostname`, `setdomainname` | Update one bounded name in an authorized namespace. |
| `SystemControl` | SystemAdmin | `sysctl`, `sysctlbyname`, `usrctl`, `system_override` | Bind an exact key and schema. Reading, writing and read-modify-write require distinct permission sets. |
| `SystemRestart` | SystemAdmin | `reboot` | Request the named transition. Permit a returning failure and a nonreturning success. |
| `KernelImage` | SystemAdmin | `kexec_file_load`, `kexec_load` | Restrict image selection to host administration. Loading and activation require separate decisions. |
| `ModuleChange` | SystemAdmin | `init_module`, `finit_module`, `delete_module` | Host-only module lifecycle. Reject unreviewed extensions at the Alunan boundary. |
| `ArchitectureControl` | ArchitectureRuntime | `arch_prctl`, `modify_ldt`, `ioperm`, `iopl`, `objc_bp_assist_cfg_np` | Restrict architecture-specific state to reviewed runtime actions. No portable grant. |
| `KernelProgram` | SystemAdmin | `bpf` | Require a reviewed object kind and command. Separate inspection, object creation and attachment. No raw program interface. |

## Observation and diagnostics

| Rule | Receiver | Native names | Contract |
| --- | --- | --- | --- |
| `AuditRead` | AuditScope | `getaudit_addr`, `getauid`, `audit_session_self`, `audit_session_port` | Return audit identity, attributes or an owned session right. Restrict right transfer. |
| `AuditSet` | AuditAdmin | `setaudit_addr`, `setauid`, `audit_session_join`, `auditctl`, `auditon`, `acct` | Apply a scoped audit, accounting or session change. Query-only commands require AuditRead. |
| `AuditEmit` | AuditSink | `audit`, `record_system_event` | Submit one bounded record. Acceptance does not prove durable storage. |
| `LogEmit` | LogSink | `log_data`, `os_fault_with_payload`, `oslog_coproc`, `proc_trace_log`, `kdebug_trace`, `kdebug_trace64`, `kdebug_trace_string` | Emit a typed log, fault or trace record with bounded fields. Restrict disclosure by sink. |
| `LogControl` | LogAdmin | `oslog_coproc_reg`, `syslog`, `kdebug_typefilter` | Split registration, filter changes, reading and destructive operations. |
| `TraceControl` | TraceTarget | `ptrace` | Separate observation, execution control and target mutation. No transfer of unrestricted process access. |
| `PerformanceSample` | Monitor | `perf_event_open`, `telemetry`, `grab_pgo_data`, `microstackshot`, `stack_snapshot_with_config`, `kas_info` | Select authorized counters or snapshots. Return a bounded sample or an owned monitoring handle. Exclude private kernel data from ordinary grants. |
