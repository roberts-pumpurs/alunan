# Linux binding index

One row per distinct active name in the [native tables](linux-slots.md).
Empty numbers mean the ABI has no selected declaration. Every stub
and unassigned number is unavailable. Follow the line in the pinned
[Linux declarations](https://github.com/torvalds/linux/blob/v6.12/include/linux/syscalls.h)
for argument types, including pointer direction and size. The handler
column preserves the kernel suffix after sys_. Two handlers or line
numbers follow x86_64 then arm64 order. The [binding rules](native.md)
determine the application result and required authority.

## Architecture declarations

The common header declares several clone layouts. Follow the selected
configuration and the [architecture argument order](https://man7.org/linux/man-pages/man2/clone.2.html).
Five handlers use architecture definitions.

* mmap takes address, length, protection, flags, descriptor and offset
  on [x86_64](https://github.com/torvalds/linux/blob/v6.12/arch/x86/kernel/sys_x86_64.c#L79)
  and [arm64](https://github.com/torvalds/linux/blob/v6.12/arch/arm64/kernel/sys.c#L21).
* rt_sigreturn uses saved context on [x86_64](https://github.com/torvalds/linux/blob/v6.12/arch/x86/kernel/signal_64.c#L246)
  and [arm64](https://github.com/torvalds/linux/blob/v6.12/arch/arm64/kernel/signal.c#L964).
* The x86_64 controls are [modify_ldt](https://github.com/torvalds/linux/blob/v6.12/arch/x86/kernel/ldt.c#L667),
  [arch_prctl](https://github.com/torvalds/linux/blob/v6.12/arch/x86/kernel/process_64.c#L983)
  and [iopl](https://github.com/torvalds/linux/blob/v6.12/arch/x86/kernel/ioport.c#L173).
  Keep these behind the architecture runtime.

## Native calls

| Name | x86_64 | arm64 | Handler | Line | Rule |
| --- | --- | --- | --- | --- | --- |
| `accept` | 43 | 202 | `accept` | 753 | [NetAccept](native-operations.md#network-and-device-access) |
| `accept4` | 288 | 242 | `accept4` | 849 | [NetAccept](native-operations.md#network-and-device-access) |
| `access` | 21 |  | `access` | 1020 | [FsCheck](native-operations.md#files-and-descriptors) |
| `acct` | 163 | 89 | `acct` | 533 | [AuditSet](native-operations.md#observation-and-diagnostics) |
| `add_key` | 248 | 217 | `add_key` | 774 | [KeyCreate](native-operations.md#identity-policy-and-administration) |
| `adjtimex` | 159 | 171 | `adjtimex` | 702 | [ClockAdjust](native-operations.md#clocks-randomness-and-timers) |
| `alarm` | 37 |  | `alarm` | 1049 | [TimerSet](native-operations.md#clocks-randomness-and-timers) |
| `arch_prctl` | 158 |  | `arch_prctl` | architecture | [ArchitectureControl](native-operations.md#identity-policy-and-administration) |
| `bind` | 49 | 200 | `bind` | 751 | [NetBind](native-operations.md#network-and-device-access) |
| `bpf` | 321 | 280 | `bpf` | 916 | [KernelProgram](native-operations.md#identity-policy-and-administration) |
| `brk` | 12 | 214 | `brk` | 769 | [HeapBoundary](native-operations.md#virtual-memory-and-sharing) |
| `cachestat` | 451 | 451 | `cachestat` | 965 | [FsCacheInspect](native-operations.md#files-and-descriptors) |
| `capget` | 125 | 90 | `capget` | 534 | [PrivilegeRead](native-operations.md#identity-policy-and-administration) |
| `capset` | 126 | 91 | `capset` | 536 | [PrivilegeSet](native-operations.md#identity-policy-and-administration) |
| `chdir` | 80 | 49 | `chdir` | 430 | [WorkingDirectorySet](native-operations.md#files-and-descriptors) |
| `chmod` | 90 |  | `chmod` | 1013 | [FsMode](native-operations.md#files-and-descriptors) |
| `chown` | 92 |  | `chown` | 1014 | [FsOwner](native-operations.md#files-and-descriptors) |
| `chroot` | 161 | 51 | `chroot` | 432 | [RootChange](native-operations.md#files-and-descriptors) |
| `clock_adjtime` | 305 | 266 | `clock_adjtime` | 877 | [ClockAdjust](native-operations.md#clocks-randomness-and-timers) |
| `clock_getres` | 229 | 114 | `clock_getres` | 600 | [ClockResolution](native-operations.md#clocks-randomness-and-timers) |
| `clock_gettime` | 228 | 113 | `clock_gettime` | 598 | [ClockRead](native-operations.md#clocks-randomness-and-timers) |
| `clock_nanosleep` | 230 | 115 | `clock_nanosleep` | 602 | [Sleep](native-operations.md#clocks-randomness-and-timers) |
| `clock_settime` | 227 | 112 | `clock_settime` | 596 | [ClockSet](native-operations.md#clocks-randomness-and-timers) |
| `clone` | 56 | 220 | `clone` | 786 to 794 | [ProcessClone](native-operations.md#processes-threads-and-signals) |
| `clone3` | 435 | 435 | `clone3` | 798 | [ProcessClone](native-operations.md#processes-threads-and-signals) |
| `close` | 3 | 57 | `close` | 445 | [FsClose](native-operations.md#files-and-descriptors) |
| `close_range` | 436 | 436 | `close_range` | 446 | [HandleCloseRange](native-operations.md#files-and-descriptors) |
| `connect` | 42 | 203 | `connect` | 754 | [NetConnect](native-operations.md#network-and-device-access) |
| `copy_file_range` | 326 | 285 | `copy_file_range` | 923 | [FsCopy](native-operations.md#files-and-descriptors) |
| `creat` | 85 |  | `creat` | 1069 | [FsOpen](native-operations.md#files-and-descriptors) |
| `delete_module` | 176 | 106 | `delete_module` | 584 | [ModuleChange](native-operations.md#identity-policy-and-administration) |
| `dup` | 32 | 23 | `dup` | 375 | [HandleDuplicate](native-operations.md#files-and-descriptors) |
| `dup2` | 33 |  | `dup2` | 1033 | [HandleDuplicate](native-operations.md#files-and-descriptors) |
| `dup3` | 292 | 24 | `dup3` | 376 | [HandleDuplicate](native-operations.md#files-and-descriptors) |
| `epoll_create` | 213 |  | `epoll_create` | 1034 | [QueueCreate](native-operations.md#asynchronous-work-and-events) |
| `epoll_create1` | 291 | 20 | `epoll_create1` | 363 | [QueueCreate](native-operations.md#asynchronous-work-and-events) |
| `epoll_ctl` | 233 | 21 | `epoll_ctl` | 364 | [QueueChange](native-operations.md#asynchronous-work-and-events) |
| `epoll_pwait` | 281 | 22 | `epoll_pwait` | 366 | [QueueWait](native-operations.md#asynchronous-work-and-events) |
| `epoll_pwait2` | 441 | 441 | `epoll_pwait2` | 370 | [QueueWait](native-operations.md#asynchronous-work-and-events) |
| `epoll_wait` | 232 |  | `epoll_wait` | 1077 | [QueueWait](native-operations.md#asynchronous-work-and-events) |
| `eventfd` | 284 |  | `eventfd` | 1036 | [CounterCreate](native-operations.md#asynchronous-work-and-events) |
| `eventfd2` | 290 | 19 | `eventfd2` | 362 | [CounterCreate](native-operations.md#asynchronous-work-and-events) |
| `execve` | 59 | 221 | `execve` | 800 | [Exec](native-operations.md#processes-threads-and-signals) |
| `execveat` | 322 | 281 | `execveat` | 917 | [Exec](native-operations.md#processes-threads-and-signals) |
| `exit` | 60 | 93 | `exit` | 539 | [ProcessExit](native-operations.md#processes-threads-and-signals) |
| `exit_group` | 231 | 94 | `exit_group` | 540 | [ProcessExit](native-operations.md#processes-threads-and-signals) |
| `faccessat` | 269 | 48 | `faccessat` | 427 | [FsCheck](native-operations.md#files-and-descriptors) |
| `faccessat2` | 439 | 439 | `faccessat2` | 428 | [FsCheck](native-operations.md#files-and-descriptors) |
| `fadvise64` | 221 | 223 | `fadvise64`, `fadvise64_64` | 1046, 803 | [FsAdvise](native-operations.md#files-and-descriptors) |
| `fallocate` | 285 | 47 | `fallocate` | 426 | [FsReserve](native-operations.md#files-and-descriptors) |
| `fanotify_init` | 300 | 262 | `fanotify_init` | 861 | [WatchCreate](native-operations.md#asynchronous-work-and-events) |
| `fanotify_mark` | 301 | 263 | `fanotify_mark` | 867 | [WatchChange](native-operations.md#asynchronous-work-and-events) |
| `fchdir` | 81 | 50 | `fchdir` | 431 | [WorkingDirectorySet](native-operations.md#files-and-descriptors) |
| `fchmod` | 91 | 52 | `fchmod` | 433 | [FsMode](native-operations.md#files-and-descriptors) |
| `fchmodat` | 268 | 53 | `fchmodat` | 434 | [FsMode](native-operations.md#files-and-descriptors) |
| `fchmodat2` | 452 | 452 | `fchmodat2` | 436 | [FsMode](native-operations.md#files-and-descriptors) |
| `fchown` | 93 | 55 | `fchown` | 440 | [FsOwner](native-operations.md#files-and-descriptors) |
| `fchownat` | 260 | 54 | `fchownat` | 438 | [FsOwner](native-operations.md#files-and-descriptors) |
| `fcntl` | 72 | 25 | `fcntl` | 377 | [HandleControl](native-operations.md#files-and-descriptors) |
| `fdatasync` | 75 | 83 | `fdatasync` | 512 | [FsSyncData](native-operations.md#files-and-descriptors) |
| `fgetxattr` | 193 | 10 | `fgetxattr` | 349 | [FsXattrRead](native-operations.md#files-and-descriptors) |
| `finit_module` | 313 | 273 | `finit_module` | 900 | [ModuleChange](native-operations.md#identity-policy-and-administration) |
| `flistxattr` | 196 | 13 | `flistxattr` | 355 | [FsXattrList](native-operations.md#files-and-descriptors) |
| `flock` | 73 | 32 | `flock` | 390 | [FsLock](native-operations.md#files-and-descriptors) |
| `fork` | 57 |  | `fork` | 1087 | [ProcessClone](native-operations.md#processes-threads-and-signals) |
| `fremovexattr` | 199 | 16 | `fremovexattr` | 360 | [FsXattrRemove](native-operations.md#files-and-descriptors) |
| `fsconfig` | 431 | 431 | `fsconfig` | 948 | [MountConfigure](native-operations.md#files-and-descriptors) |
| `fsetxattr` | 190 | 7 | `fsetxattr` | 343 | [FsXattrWrite](native-operations.md#files-and-descriptors) |
| `fsmount` | 432 | 432 | `fsmount` | 950 | [MountCreate](native-operations.md#files-and-descriptors) |
| `fsopen` | 430 | 430 | `fsopen` | 947 | [MountPrepare](native-operations.md#files-and-descriptors) |
| `fspick` | 433 | 433 | `fspick` | 951 | [MountPrepare](native-operations.md#files-and-descriptors) |
| `fstat` | 5 | 80 | `newfstat` | 504 | [FsInspect](native-operations.md#files-and-descriptors) |
| `fstatfs` | 138 | 44 | `fstatfs` | 411 | [VolumeInspect](native-operations.md#files-and-descriptors) |
| `fsync` | 74 | 82 | `fsync` | 511 | [FsSync](native-operations.md#files-and-descriptors) |
| `ftruncate` | 77 | 46 | `ftruncate` | 421 | [FsTruncate](native-operations.md#files-and-descriptors) |
| `futex` | 202 | 98 | `futex` | 546 | [WordControl](native-operations.md#pipes-messages-and-synchronization) |
| `futex_requeue` | 456 | 456 | `futex_requeue` | 568 | [WordRequeue](native-operations.md#pipes-messages-and-synchronization) |
| `futex_wait` | 455 | 455 | `futex_wait` | 564 | [WordWait](native-operations.md#pipes-messages-and-synchronization) |
| `futex_waitv` | 449 | 449 | `futex_waitv` | 558 | [WordWait](native-operations.md#pipes-messages-and-synchronization) |
| `futex_wake` | 454 | 454 | `futex_wake` | 562 | [WordWake](native-operations.md#pipes-messages-and-synchronization) |
| `futimesat` | 261 |  | `futimesat` | 1059 | [FsTimes](native-operations.md#files-and-descriptors) |
| `get_mempolicy` | 239 | 236 | `get_mempolicy` | 830 | [MemoryPolicyRead](native-operations.md#virtual-memory-and-sharing) |
| `get_robust_list` | 274 | 100 | `get_robust_list` | 552 | [ThreadRegistration](native-operations.md#processes-threads-and-signals) |
| `getcpu` | 309 | 168 | `getcpu` | 697 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `getcwd` | 79 | 17 | `getcwd` | 361 | [WorkingDirectoryRead](native-operations.md#files-and-descriptors) |
| `getdents` | 78 |  | `getdents` | 1070 | [FsList](native-operations.md#files-and-descriptors) |
| `getdents64` | 217 | 61 | `getdents64` | 454 | [FsList](native-operations.md#files-and-descriptors) |
| `getegid` | 108 | 177 | `getegid` | 709 | [IdentityRead](native-operations.md#identity-policy-and-administration) |
| `geteuid` | 107 | 175 | `geteuid` | 707 | [IdentityRead](native-operations.md#identity-policy-and-administration) |
| `getgid` | 104 | 176 | `getgid` | 708 | [IdentityRead](native-operations.md#identity-policy-and-administration) |
| `getgroups` | 115 | 158 | `getgroups` | 684 | [IdentityRead](native-operations.md#identity-policy-and-administration) |
| `getitimer` | 36 | 102 | `getitimer` | 575 | [TimerRead](native-operations.md#clocks-randomness-and-timers) |
| `getpeername` | 52 | 205 | `getpeername` | 756 | [NetPeer](native-operations.md#network-and-device-access) |
| `getpgid` | 121 | 155 | `getpgid` | 681 | [ProcessIdentity](native-operations.md#identity-policy-and-administration) |
| `getpgrp` | 111 |  | `getpgrp` | 1050 | [ProcessIdentity](native-operations.md#identity-policy-and-administration) |
| `getpid` | 39 | 172 | `getpid` | 704 | [ProcessIdentity](native-operations.md#identity-policy-and-administration) |
| `getppid` | 110 | 173 | `getppid` | 705 | [ProcessIdentity](native-operations.md#identity-policy-and-administration) |
| `getpriority` | 140 | 141 | `getpriority` | 666 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `getrandom` | 318 | 278 | `getrandom` | 913 | [Entropy](native-operations.md#clocks-randomness-and-timers) |
| `getresgid` | 120 | 150 | `getresgid` | 676 | [IdentityRead](native-operations.md#identity-policy-and-administration) |
| `getresuid` | 118 | 148 | `getresuid` | 674 | [IdentityRead](native-operations.md#identity-policy-and-administration) |
| `getrlimit` | 97 | 163 | `getrlimit` | 689 | [LimitRead](native-operations.md#processes-threads-and-signals) |
| `getrusage` | 98 | 165 | `getrusage` | 693 | [UsageRead](native-operations.md#processes-threads-and-signals) |
| `getsid` | 124 | 156 | `getsid` | 682 | [ProcessIdentity](native-operations.md#identity-policy-and-administration) |
| `getsockname` | 51 | 204 | `getsockname` | 755 | [NetLocal](native-operations.md#network-and-device-access) |
| `getsockopt` | 55 | 209 | `getsockopt` | 763 | [SocketOptionRead](native-operations.md#network-and-device-access) |
| `gettid` | 186 | 178 | `gettid` | 710 | [ProcessIdentity](native-operations.md#identity-policy-and-administration) |
| `gettimeofday` | 96 | 169 | `gettimeofday` | 698 | [WallNow](native-operations.md#clocks-randomness-and-timers) |
| `getuid` | 102 | 174 | `getuid` | 706 | [IdentityRead](native-operations.md#identity-policy-and-administration) |
| `getxattr` | 191 | 8 | `getxattr` | 345 | [FsXattrRead](native-operations.md#files-and-descriptors) |
| `init_module` | 175 | 105 | `init_module` | 582 | [ModuleChange](native-operations.md#identity-policy-and-administration) |
| `inotify_add_watch` | 254 | 27 | `inotify_add_watch` | 383 | [WatchChange](native-operations.md#asynchronous-work-and-events) |
| `inotify_init` | 253 |  | `inotify_init` | 1035 | [WatchCreate](native-operations.md#asynchronous-work-and-events) |
| `inotify_init1` | 294 | 26 | `inotify_init1` | 382 | [WatchCreate](native-operations.md#asynchronous-work-and-events) |
| `inotify_rm_watch` | 255 | 28 | `inotify_rm_watch` | 385 | [WatchChange](native-operations.md#asynchronous-work-and-events) |
| `io_cancel` | 210 | 3 | `io_cancel` | 308 | [AsyncCancel](native-operations.md#asynchronous-work-and-events) |
| `io_destroy` | 207 | 1 | `io_destroy` | 305 | [AsyncDestroy](native-operations.md#asynchronous-work-and-events) |
| `io_getevents` | 208 | 4 | `io_getevents` | 310 | [AsyncWait](native-operations.md#asynchronous-work-and-events) |
| `io_pgetevents` | 333 | 292 | `io_pgetevents` | 320 | [AsyncWait](native-operations.md#asynchronous-work-and-events) |
| `io_setup` | 206 | 0 | `io_setup` | 304 | [AsyncCreate](native-operations.md#asynchronous-work-and-events) |
| `io_submit` | 209 | 2 | `io_submit` | 306 | [AsyncSubmit](native-operations.md#asynchronous-work-and-events) |
| `io_uring_enter` | 426 | 426 | `io_uring_enter` | 334 | [AsyncSubmit](native-operations.md#asynchronous-work-and-events) |
| `io_uring_register` | 427 | 427 | `io_uring_register` | 337 | [AsyncRegister](native-operations.md#asynchronous-work-and-events) |
| `io_uring_setup` | 425 | 425 | `io_uring_setup` | 332 | [AsyncCreate](native-operations.md#asynchronous-work-and-events) |
| `ioctl` | 16 | 29 | `ioctl` | 386 | [DeviceCommand](native-operations.md#network-and-device-access) |
| `ioperm` | 173 |  | `ioperm` | 980 | [ArchitectureControl](native-operations.md#identity-policy-and-administration) |
| `iopl` | 172 |  | `iopl` | architecture | [ArchitectureControl](native-operations.md#identity-policy-and-administration) |
| `ioprio_get` | 252 | 31 | `ioprio_get` | 389 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `ioprio_set` | 251 | 30 | `ioprio_set` | 388 | [SchedulerSet](native-operations.md#processes-threads-and-signals) |
| `kcmp` | 312 | 272 | `kcmp` | 898 | [ProcessInspect](native-operations.md#processes-threads-and-signals) |
| `kexec_file_load` | 320 | 294 | `kexec_file_load` | 1117 | [KernelImage](native-operations.md#identity-policy-and-administration) |
| `kexec_load` | 246 | 104 | `kexec_load` | 579 | [KernelImage](native-operations.md#identity-policy-and-administration) |
| `keyctl` | 250 | 219 | `keyctl` | 783 | [KeyControl](native-operations.md#identity-policy-and-administration) |
| `kill` | 62 | 129 | `kill` | 641 | [SignalSend](native-operations.md#processes-threads-and-signals) |
| `landlock_add_rule` | 445 | 445 | `landlock_add_rule` | 958 | [PolicyAdd](native-operations.md#identity-policy-and-administration) |
| `landlock_create_ruleset` | 444 | 444 | `landlock_create_ruleset` | 956 | [PolicyCreate](native-operations.md#identity-policy-and-administration) |
| `landlock_restrict_self` | 446 | 446 | `landlock_restrict_self` | 960 | [PolicyApply](native-operations.md#identity-policy-and-administration) |
| `lchown` | 94 |  | `lchown` | 1018 | [FsOwner](native-operations.md#files-and-descriptors) |
| `lgetxattr` | 192 | 9 | `lgetxattr` | 347 | [FsXattrRead](native-operations.md#files-and-descriptors) |
| `link` | 86 |  | `link` | 1008 | [FsLink](native-operations.md#files-and-descriptors) |
| `linkat` | 265 | 37 | `linkat` | 397 | [FsLink](native-operations.md#files-and-descriptors) |
| `listen` | 50 | 201 | `listen` | 752 | [NetListen](native-operations.md#network-and-device-access) |
| `listmount` | 458 | 458 | `listmount` | 417 | [VolumeInspect](native-operations.md#files-and-descriptors) |
| `listxattr` | 194 | 11 | `listxattr` | 351 | [FsXattrList](native-operations.md#files-and-descriptors) |
| `llistxattr` | 195 | 12 | `llistxattr` | 353 | [FsXattrList](native-operations.md#files-and-descriptors) |
| `lremovexattr` | 198 | 15 | `lremovexattr` | 358 | [FsXattrRemove](native-operations.md#files-and-descriptors) |
| `lseek` | 8 | 62 | `lseek` | 460 | [FsSeek](native-operations.md#files-and-descriptors) |
| `lsetxattr` | 189 | 6 | `lsetxattr` | 341 | [FsXattrWrite](native-operations.md#files-and-descriptors) |
| `lsm_get_self_attr` | 459 | 459 | `lsm_get_self_attr` | 969 | [PrivilegeRead](native-operations.md#identity-policy-and-administration) |
| `lsm_list_modules` | 461 | 461 | `lsm_list_modules` | 973 | [PrivilegeRead](native-operations.md#identity-policy-and-administration) |
| `lsm_set_self_attr` | 460 | 460 | `lsm_set_self_attr` | 971 | [PrivilegeSet](native-operations.md#identity-policy-and-administration) |
| `lstat` | 6 |  | `newlstat` | 1044 | [FsInspect](native-operations.md#files-and-descriptors) |
| `madvise` | 28 | 233 | `madvise` | 817 | [MemoryAdvice](native-operations.md#virtual-memory-and-sharing) |
| `map_shadow_stack` | 453 | 453 | `map_shadow_stack` | 968 | [LoaderMap](native-operations.md#virtual-memory-and-sharing) |
| `mbind` | 237 | 235 | `mbind` | 825 | [MemoryPolicySet](native-operations.md#virtual-memory-and-sharing) |
| `membarrier` | 324 | 283 | `membarrier` | 921 | [MemoryBarrier](native-operations.md#virtual-memory-and-sharing) |
| `memfd_create` | 319 | 279 | `memfd_create` | 915 | [MemoryFile](native-operations.md#virtual-memory-and-sharing) |
| `memfd_secret` | 447 | 447 | `memfd_secret` | 961 | [MemoryFile](native-operations.md#virtual-memory-and-sharing) |
| `migrate_pages` | 256 | 238 | `migrate_pages` | 836 | [MemoryMigrate](native-operations.md#virtual-memory-and-sharing) |
| `mincore` | 27 | 232 | `mincore` | 815 | [MemoryInspect](native-operations.md#virtual-memory-and-sharing) |
| `mkdir` | 83 |  | `mkdir` | 1016 | [FsMkdir](native-operations.md#files-and-descriptors) |
| `mkdirat` | 258 | 34 | `mkdirat` | 393 | [FsMkdir](native-operations.md#files-and-descriptors) |
| `mknod` | 133 |  | `mknod` | 1011 | [FsNodeCreate](native-operations.md#files-and-descriptors) |
| `mknodat` | 259 | 33 | `mknodat` | 391 | [FsNodeCreate](native-operations.md#files-and-descriptors) |
| `mlock` | 149 | 228 | `mlock` | 811 | [MemoryPin](native-operations.md#virtual-memory-and-sharing) |
| `mlock2` | 325 | 284 | `mlock2` | 922 | [MemoryPin](native-operations.md#virtual-memory-and-sharing) |
| `mlockall` | 151 | 230 | `mlockall` | 813 | [MemoryPin](native-operations.md#virtual-memory-and-sharing) |
| `mmap` | 9 | 222 | `mmap` | architecture | [Map](native-operations.md#virtual-memory-and-sharing) |
| `modify_ldt` | 154 |  | `modify_ldt` | architecture | [ArchitectureControl](native-operations.md#identity-policy-and-administration) |
| `mount` | 165 | 40 | `mount` | 402 | [MountCreate](native-operations.md#files-and-descriptors) |
| `mount_setattr` | 442 | 442 | `mount_setattr` | 944 | [MountConfigure](native-operations.md#files-and-descriptors) |
| `move_mount` | 429 | 429 | `move_mount` | 941 | [MountMove](native-operations.md#files-and-descriptors) |
| `move_pages` | 279 | 239 | `move_pages` | 839 | [MemoryMigrate](native-operations.md#virtual-memory-and-sharing) |
| `mprotect` | 10 | 226 | `mprotect` | 808 | [Protect](native-operations.md#virtual-memory-and-sharing) |
| `mq_getsetattr` | 245 | 185 | `mq_getsetattr` | 717 | [MessageControl](native-operations.md#pipes-messages-and-synchronization) |
| `mq_notify` | 244 | 184 | `mq_notify` | 716 | [MessageNotify](native-operations.md#pipes-messages-and-synchronization) |
| `mq_open` | 240 | 180 | `mq_open` | 712 | [MessageQueueOpen](native-operations.md#pipes-messages-and-synchronization) |
| `mq_timedreceive` | 243 | 183 | `mq_timedreceive` | 715 | [MessageReceive](native-operations.md#pipes-messages-and-synchronization) |
| `mq_timedsend` | 242 | 182 | `mq_timedsend` | 714 | [MessageSend](native-operations.md#pipes-messages-and-synchronization) |
| `mq_unlink` | 241 | 181 | `mq_unlink` | 713 | [MessageQueueRemove](native-operations.md#pipes-messages-and-synchronization) |
| `mremap` | 25 | 216 | `mremap` | 771 | [Remap](native-operations.md#virtual-memory-and-sharing) |
| `mseal` | 462 | 462 | `mseal` | 824 | [MapSeal](native-operations.md#virtual-memory-and-sharing) |
| `msgctl` | 71 | 187 | `msgctl` | 728 | [MessageControl](native-operations.md#pipes-messages-and-synchronization) |
| `msgget` | 68 | 186 | `msgget` | 726 | [MessageQueueOpen](native-operations.md#pipes-messages-and-synchronization) |
| `msgrcv` | 70 | 188 | `msgrcv` | 729 | [MessageReceive](native-operations.md#pipes-messages-and-synchronization) |
| `msgsnd` | 69 | 189 | `msgsnd` | 731 | [MessageSend](native-operations.md#pipes-messages-and-synchronization) |
| `msync` | 26 | 227 | `msync` | 810 | [MapSync](native-operations.md#virtual-memory-and-sharing) |
| `munlock` | 150 | 229 | `munlock` | 812 | [MemoryUnpin](native-operations.md#virtual-memory-and-sharing) |
| `munlockall` | 152 | 231 | `munlockall` | 814 | [MemoryUnpin](native-operations.md#virtual-memory-and-sharing) |
| `munmap` | 11 | 215 | `munmap` | 770 | [Unmap](native-operations.md#virtual-memory-and-sharing) |
| `name_to_handle_at` | 303 | 264 | `name_to_handle_at` | 871 | [FsExportId](native-operations.md#files-and-descriptors) |
| `nanosleep` | 35 | 101 | `nanosleep` | 571 | [Sleep](native-operations.md#clocks-randomness-and-timers) |
| `newfstatat` | 262 | 79 | `newfstatat` | 502 | [FsInspect](native-operations.md#files-and-descriptors) |
| `open` | 2 |  | `open` | 1006 | [FsOpen](native-operations.md#files-and-descriptors) |
| `open_by_handle_at` | 304 | 265 | `open_by_handle_at` | 874 | [FsOpenById](native-operations.md#files-and-descriptors) |
| `open_tree` | 428 | 428 | `open_tree` | 940 | [MountPrepare](native-operations.md#files-and-descriptors) |
| `openat` | 257 | 56 | `openat` | 441 | [FsOpen](native-operations.md#files-and-descriptors) |
| `openat2` | 437 | 437 | `openat2` | 443 | [FsOpen](native-operations.md#files-and-descriptors) |
| `pause` | 34 |  | `pause` | 1051 | [SignalWait](native-operations.md#processes-threads-and-signals) |
| `perf_event_open` | 298 | 241 | `perf_event_open` | 846 | [PerformanceSample](native-operations.md#observation-and-diagnostics) |
| `personality` | 135 | 92 | `personality` | 538 | [ProcessControl](native-operations.md#processes-threads-and-signals) |
| `pidfd_getfd` | 438 | 438 | `pidfd_getfd` | 955 | [ProcessHandleImport](native-operations.md#processes-threads-and-signals) |
| `pidfd_open` | 434 | 434 | `pidfd_open` | 883 | [ProcessOpen](native-operations.md#processes-threads-and-signals) |
| `pidfd_send_signal` | 424 | 424 | `pidfd_send_signal` | 952 | [SignalSend](native-operations.md#processes-threads-and-signals) |
| `pipe` | 22 |  | `pipe` | 1032 | [PipeCreate](native-operations.md#pipes-messages-and-synchronization) |
| `pipe2` | 293 | 59 | `pipe2` | 449 | [PipeCreate](native-operations.md#pipes-messages-and-synchronization) |
| `pivot_root` | 155 | 41 | `pivot_root` | 405 | [RootChange](native-operations.md#files-and-descriptors) |
| `pkey_alloc` | 330 | 289 | `pkey_alloc` | 934 | [MemoryKeyCreate](native-operations.md#virtual-memory-and-sharing) |
| `pkey_free` | 331 | 290 | `pkey_free` | 935 | [MemoryKeyRelease](native-operations.md#virtual-memory-and-sharing) |
| `pkey_mprotect` | 329 | 288 | `pkey_mprotect` | 932 | [Protect](native-operations.md#virtual-memory-and-sharing) |
| `poll` | 7 |  | `poll` | 1075 | [ReadyWait](native-operations.md#asynchronous-work-and-events) |
| `ppoll` | 271 | 73 | `ppoll` | 487 | [ReadyWait](native-operations.md#asynchronous-work-and-events) |
| `prctl` | 157 | 167 | `prctl` | 695 | [ProcessControl](native-operations.md#processes-threads-and-signals) |
| `pread64` | 17 | 67 | `pread64` | 471 | [FsReadAt](native-operations.md#files-and-descriptors) |
| `preadv` | 295 | 69 | `preadv` | 475 | [FsReadAt](native-operations.md#files-and-descriptors) |
| `preadv2` | 327 | 286 | `preadv2` | 926 | [FsReadAt](native-operations.md#files-and-descriptors) |
| `prlimit64` | 302 | 261 | `prlimit64` | 858 | [LimitSet](native-operations.md#processes-threads-and-signals) |
| `process_madvise` | 440 | 440 | `process_madvise` | 818 | [MemoryAdvice](native-operations.md#virtual-memory-and-sharing) |
| `process_mrelease` | 448 | 448 | `process_mrelease` | 820 | [MemoryRelease](native-operations.md#virtual-memory-and-sharing) |
| `process_vm_readv` | 310 | 270 | `process_vm_readv` | 886 | [ProcessRead](native-operations.md#processes-threads-and-signals) |
| `process_vm_writev` | 311 | 271 | `process_vm_writev` | 892 | [ProcessWrite](native-operations.md#processes-threads-and-signals) |
| `pselect6` | 270 | 72 | `pselect6` | 481 | [ReadyWait](native-operations.md#asynchronous-work-and-events) |
| `ptrace` | 101 | 117 | `ptrace` | 620 | [TraceControl](native-operations.md#observation-and-diagnostics) |
| `pwrite64` | 18 | 68 | `pwrite64` | 473 | [FsWriteAt](native-operations.md#files-and-descriptors) |
| `pwritev` | 296 | 70 | `pwritev` | 477 | [FsWriteAt](native-operations.md#files-and-descriptors) |
| `pwritev2` | 328 | 287 | `pwritev2` | 929 | [FsWriteAt](native-operations.md#files-and-descriptors) |
| `quotactl` | 179 | 60 | `quotactl` | 450 | [FsQuota](native-operations.md#files-and-descriptors) |
| `quotactl_fd` | 443 | 443 | `quotactl_fd` | 452 | [FsQuota](native-operations.md#files-and-descriptors) |
| `read` | 0 | 63 | `read` | 462 | [FsRead](native-operations.md#files-and-descriptors) |
| `readahead` | 187 | 213 | `readahead` | 768 | [FsAdvise](native-operations.md#files-and-descriptors) |
| `readlink` | 89 |  | `readlink` | 1162 | [FsReadLink](native-operations.md#files-and-descriptors) |
| `readlinkat` | 267 | 78 | `readlinkat` | 500 | [FsReadLink](native-operations.md#files-and-descriptors) |
| `readv` | 19 | 65 | `readv` | 465 | [FsRead](native-operations.md#files-and-descriptors) |
| `reboot` | 169 | 142 | `reboot` | 667 | [SystemRestart](native-operations.md#identity-policy-and-administration) |
| `recvfrom` | 45 | 207 | `recvfrom` | 759 | [NetReceive](native-operations.md#network-and-device-access) |
| `recvmmsg` | 299 | 243 | `recvmmsg` | 850 | [NetReceive](native-operations.md#network-and-device-access) |
| `recvmsg` | 47 | 212 | `recvmsg` | 767 | [NetReceive](native-operations.md#network-and-device-access) |
| `remap_file_pages` | 216 | 234 | `remap_file_pages` | 821 | [Remap](native-operations.md#virtual-memory-and-sharing) |
| `removexattr` | 197 | 14 | `removexattr` | 356 | [FsXattrRemove](native-operations.md#files-and-descriptors) |
| `rename` | 82 |  | `rename` | 1021 | [FsRename](native-operations.md#files-and-descriptors) |
| `renameat` | 264 | 38 | `renameat` | 399 | [FsRename](native-operations.md#files-and-descriptors) |
| `renameat2` | 316 | 276 | `renameat2` | 908 | [FsRename](native-operations.md#files-and-descriptors) |
| `request_key` | 249 | 218 | `request_key` | 779 | [KeyRequest](native-operations.md#identity-policy-and-administration) |
| `restart_syscall` | 219 | 128 | `restart_syscall` | 640 | [RuntimeReturn](native-operations.md#processes-threads-and-signals) |
| `rmdir` | 84 |  | `rmdir` | 1017 | [FsRmdir](native-operations.md#files-and-descriptors) |
| `rseq` | 334 | 293 | `rseq` | 938 | [ThreadRegistration](native-operations.md#processes-threads-and-signals) |
| `rt_sigaction` | 13 | 134 | `rt_sigaction` | 648 | [SignalDisposition](native-operations.md#processes-threads-and-signals) |
| `rt_sigpending` | 127 | 136 | `rt_sigpending` | 655 | [SignalPending](native-operations.md#processes-threads-and-signals) |
| `rt_sigprocmask` | 14 | 135 | `rt_sigprocmask` | 653 | [SignalMask](native-operations.md#processes-threads-and-signals) |
| `rt_sigqueueinfo` | 129 | 138 | `rt_sigqueueinfo` | 664 | [SignalSend](native-operations.md#processes-threads-and-signals) |
| `rt_sigreturn` | 15 | 139 | `rt_sigreturn` | architecture | [RuntimeReturn](native-operations.md#processes-threads-and-signals) |
| `rt_sigsuspend` | 130 | 133 | `rt_sigsuspend` | 646 | [SignalWait](native-operations.md#processes-threads-and-signals) |
| `rt_sigtimedwait` | 128 | 137 | `rt_sigtimedwait` | 656 | [SignalWait](native-operations.md#processes-threads-and-signals) |
| `rt_tgsigqueueinfo` | 297 | 240 | `rt_tgsigqueueinfo` | 844 | [SignalSend](native-operations.md#processes-threads-and-signals) |
| `sched_get_priority_max` | 146 | 125 | `sched_get_priority_max` | 634 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `sched_get_priority_min` | 147 | 126 | `sched_get_priority_min` | 635 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `sched_getaffinity` | 204 | 123 | `sched_getaffinity` | 631 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `sched_getattr` | 315 | 275 | `sched_getattr` | 904 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `sched_getparam` | 143 | 121 | `sched_getparam` | 627 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `sched_getscheduler` | 145 | 120 | `sched_getscheduler` | 626 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `sched_rr_get_interval` | 148 | 127 | `sched_rr_get_interval` | 636 | [SchedulerRead](native-operations.md#processes-threads-and-signals) |
| `sched_setaffinity` | 203 | 122 | `sched_setaffinity` | 629 | [SchedulerSet](native-operations.md#processes-threads-and-signals) |
| `sched_setattr` | 314 | 274 | `sched_setattr` | 901 | [SchedulerSet](native-operations.md#processes-threads-and-signals) |
| `sched_setparam` | 142 | 118 | `sched_setparam` | 622 | [SchedulerSet](native-operations.md#processes-threads-and-signals) |
| `sched_setscheduler` | 144 | 119 | `sched_setscheduler` | 624 | [SchedulerSet](native-operations.md#processes-threads-and-signals) |
| `sched_yield` | 24 | 124 | `sched_yield` | 633 | [Yield](native-operations.md#processes-threads-and-signals) |
| `seccomp` | 317 | 277 | `seccomp` | 911 | [PolicyApply](native-operations.md#identity-policy-and-administration) |
| `select` | 23 |  | `select` | 1073 | [ReadyWait](native-operations.md#asynchronous-work-and-events) |
| `semctl` | 66 | 191 | `semctl` | 734 | [SemaphoreControl](native-operations.md#pipes-messages-and-synchronization) |
| `semget` | 64 | 190 | `semget` | 733 | [SemaphoreOpen](native-operations.md#pipes-messages-and-synchronization) |
| `semop` | 65 | 193 | `semop` | 742 | [SemaphoreBatch](native-operations.md#pipes-messages-and-synchronization) |
| `semtimedop` | 220 | 192 | `semtimedop` | 736 | [SemaphoreBatch](native-operations.md#pipes-messages-and-synchronization) |
| `sendfile` | 40 | 71 | `sendfile64` | 479 | [FsCopy](native-operations.md#files-and-descriptors) |
| `sendmmsg` | 307 | 269 | `sendmmsg` | 884 | [NetSend](native-operations.md#network-and-device-access) |
| `sendmsg` | 46 | 211 | `sendmsg` | 766 | [NetSend](native-operations.md#network-and-device-access) |
| `sendto` | 44 | 206 | `sendto` | 757 | [NetSend](native-operations.md#network-and-device-access) |
| `set_mempolicy` | 238 | 237 | `set_mempolicy` | 834 | [MemoryPolicySet](native-operations.md#virtual-memory-and-sharing) |
| `set_mempolicy_home_node` | 450 | 450 | `set_mempolicy_home_node` | 962 | [MemoryPolicySet](native-operations.md#virtual-memory-and-sharing) |
| `set_robust_list` | 273 | 99 | `set_robust_list` | 555 | [ThreadRegistration](native-operations.md#processes-threads-and-signals) |
| `set_tid_address` | 218 | 96 | `set_tid_address` | 544 | [ThreadRegistration](native-operations.md#processes-threads-and-signals) |
| `setdomainname` | 171 | 162 | `setdomainname` | 688 | [SystemNameSet](native-operations.md#identity-policy-and-administration) |
| `setfsgid` | 123 | 152 | `setfsgid` | 678 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setfsuid` | 122 | 151 | `setfsuid` | 677 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setgid` | 106 | 144 | `setgid` | 670 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setgroups` | 116 | 159 | `setgroups` | 685 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `sethostname` | 170 | 161 | `sethostname` | 687 | [SystemNameSet](native-operations.md#identity-policy-and-administration) |
| `setitimer` | 38 | 103 | `setitimer` | 576 | [TimerSet](native-operations.md#clocks-randomness-and-timers) |
| `setns` | 308 | 268 | `setns` | 882 | [NamespaceChange](native-operations.md#identity-policy-and-administration) |
| `setpgid` | 109 | 154 | `setpgid` | 680 | [ProcessGroupSet](native-operations.md#processes-threads-and-signals) |
| `setpriority` | 141 | 140 | `setpriority` | 665 | [SchedulerSet](native-operations.md#processes-threads-and-signals) |
| `setregid` | 114 | 143 | `setregid` | 669 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setresgid` | 119 | 149 | `setresgid` | 675 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setresuid` | 117 | 147 | `setresuid` | 673 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setreuid` | 113 | 145 | `setreuid` | 671 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setrlimit` | 160 | 164 | `setrlimit` | 691 | [LimitSet](native-operations.md#processes-threads-and-signals) |
| `setsid` | 112 | 157 | `setsid` | 683 | [ProcessGroupSet](native-operations.md#processes-threads-and-signals) |
| `setsockopt` | 54 | 208 | `setsockopt` | 761 | [SocketOptionSet](native-operations.md#network-and-device-access) |
| `settimeofday` | 164 | 170 | `settimeofday` | 700 | [ClockSet](native-operations.md#clocks-randomness-and-timers) |
| `setuid` | 105 | 146 | `setuid` | 672 | [IdentitySet](native-operations.md#identity-policy-and-administration) |
| `setxattr` | 188 | 5 | `setxattr` | 339 | [FsXattrWrite](native-operations.md#files-and-descriptors) |
| `shmat` | 30 | 196 | `shmat` | 747 | [SharedAttach](native-operations.md#virtual-memory-and-sharing) |
| `shmctl` | 31 | 195 | `shmctl` | 746 | [SharedControl](native-operations.md#virtual-memory-and-sharing) |
| `shmdt` | 67 | 197 | `shmdt` | 748 | [SharedDetach](native-operations.md#virtual-memory-and-sharing) |
| `shmget` | 29 | 194 | `shmget` | 744 | [SharedOpen](native-operations.md#virtual-memory-and-sharing) |
| `shutdown` | 48 | 210 | `shutdown` | 765 | [NetShutdown](native-operations.md#network-and-device-access) |
| `sigaltstack` | 131 | 132 | `sigaltstack` | 644 | [SignalDisposition](native-operations.md#processes-threads-and-signals) |
| `signalfd` | 282 |  | `signalfd` | 1037 | [SignalStream](native-operations.md#processes-threads-and-signals) |
| `signalfd4` | 289 | 74 | `signalfd4` | 493 | [SignalStream](native-operations.md#processes-threads-and-signals) |
| `socket` | 41 | 198 | `socket` | 749 | [SocketCreate](native-operations.md#network-and-device-access) |
| `socketpair` | 53 | 199 | `socketpair` | 750 | [SocketPair](native-operations.md#network-and-device-access) |
| `splice` | 275 | 76 | `splice` | 496 | [FsCopy](native-operations.md#files-and-descriptors) |
| `stat` | 4 |  | `newstat` | 1042 | [FsInspect](native-operations.md#files-and-descriptors) |
| `statfs` | 137 | 43 | `statfs` | 407 | [VolumeInspect](native-operations.md#files-and-descriptors) |
| `statmount` | 457 | 457 | `statmount` | 414 | [VolumeInspect](native-operations.md#files-and-descriptors) |
| `statx` | 332 | 291 | `statx` | 936 | [FsInspect](native-operations.md#files-and-descriptors) |
| `swapoff` | 168 | 225 | `swapoff` | 807 | [SwapControl](native-operations.md#virtual-memory-and-sharing) |
| `swapon` | 167 | 224 | `swapon` | 806 | [SwapControl](native-operations.md#virtual-memory-and-sharing) |
| `symlink` | 88 |  | `symlink` | 1023 | [FsSymlink](native-operations.md#files-and-descriptors) |
| `symlinkat` | 266 | 36 | `symlinkat` | 395 | [FsSymlink](native-operations.md#files-and-descriptors) |
| `sync` | 162 | 81 | `sync` | 510 | [SystemSync](native-operations.md#files-and-descriptors) |
| `sync_file_range` | 277 | 84 | `sync_file_range` | 515 | [FsSyncRange](native-operations.md#files-and-descriptors) |
| `syncfs` | 306 | 267 | `syncfs` | 881 | [VolumeSync](native-operations.md#files-and-descriptors) |
| `sysfs` | 139 |  | `sysfs` | 1085 | [VolumeInspect](native-operations.md#files-and-descriptors) |
| `sysinfo` | 99 | 179 | `sysinfo` | 711 | [SystemRead](native-operations.md#identity-policy-and-administration) |
| `syslog` | 103 | 116 | `syslog` | 619 | [LogControl](native-operations.md#observation-and-diagnostics) |
| `tee` | 276 | 77 | `tee` | 499 | [FsCopy](native-operations.md#files-and-descriptors) |
| `tgkill` | 234 | 131 | `tgkill` | 643 | [SignalSend](native-operations.md#processes-threads-and-signals) |
| `time` | 201 |  | `time` | 1052 | [WallNow](native-operations.md#clocks-randomness-and-timers) |
| `timer_create` | 222 | 107 | `timer_create` | 586 | [TimerCreate](native-operations.md#clocks-randomness-and-timers) |
| `timer_delete` | 226 | 111 | `timer_delete` | 595 | [TimerDelete](native-operations.md#clocks-randomness-and-timers) |
| `timer_getoverrun` | 225 | 109 | `timer_getoverrun` | 591 | [TimerRead](native-operations.md#clocks-randomness-and-timers) |
| `timer_gettime` | 224 | 108 | `timer_gettime` | 589 | [TimerRead](native-operations.md#clocks-randomness-and-timers) |
| `timer_settime` | 223 | 110 | `timer_settime` | 592 | [TimerSet](native-operations.md#clocks-randomness-and-timers) |
| `timerfd_create` | 283 | 85 | `timerfd_create` | 517 | [TimerCreate](native-operations.md#clocks-randomness-and-timers) |
| `timerfd_gettime` | 287 | 87 | `timerfd_gettime` | 521 | [TimerRead](native-operations.md#clocks-randomness-and-timers) |
| `timerfd_settime` | 286 | 86 | `timerfd_settime` | 518 | [TimerSet](native-operations.md#clocks-randomness-and-timers) |
| `times` | 100 | 153 | `times` | 679 | [UsageRead](native-operations.md#processes-threads-and-signals) |
| `tkill` | 200 | 130 | `tkill` | 642 | [SignalSend](native-operations.md#processes-threads-and-signals) |
| `truncate` | 76 | 45 | `truncate` | 420 | [FsTruncate](native-operations.md#files-and-descriptors) |
| `umask` | 95 | 166 | `umask` | 694 | [CreationMask](native-operations.md#files-and-descriptors) |
| `umount2` | 166 | 39 | `umount` | 401 | [MountRemove](native-operations.md#files-and-descriptors) |
| `uname` | 63 | 160 | `newuname` | 686 | [SystemRead](native-operations.md#identity-policy-and-administration) |
| `unlink` | 87 |  | `unlink` | 1010 | [FsRemove](native-operations.md#files-and-descriptors) |
| `unlinkat` | 263 | 35 | `unlinkat` | 394 | [FsRemove](native-operations.md#files-and-descriptors) |
| `unshare` | 272 | 97 | `unshare` | 545 | [NamespaceChange](native-operations.md#identity-policy-and-administration) |
| `uretprobe` | 335 |  | `uretprobe` | 982 | [RuntimeReturn](native-operations.md#processes-threads-and-signals) |
| `userfaultfd` | 323 | 282 | `userfaultfd` | 920 | [FaultStream](native-operations.md#virtual-memory-and-sharing) |
| `ustat` | 136 |  | `ustat` | 1079 | [VolumeInspect](native-operations.md#files-and-descriptors) |
| `utime` | 132 |  | `utime` | 1055 | [FsTimes](native-operations.md#files-and-descriptors) |
| `utimensat` | 280 | 88 | `utimensat` | 527 | [FsTimes](native-operations.md#files-and-descriptors) |
| `utimes` | 235 |  | `utimes` | 1057 | [FsTimes](native-operations.md#files-and-descriptors) |
| `vfork` | 58 |  | `vfork` | 1080 | [ProcessClone](native-operations.md#processes-threads-and-signals) |
| `vhangup` | 153 | 58 | `vhangup` | 448 | [TerminalRevoke](native-operations.md#network-and-device-access) |
| `vmsplice` | 278 | 75 | `vmsplice` | 494 | [FsCopy](native-operations.md#files-and-descriptors) |
| `wait4` | 61 | 260 | `wait4` | 856 | [ChildWait](native-operations.md#processes-threads-and-signals) |
| `waitid` | 247 | 95 | `waitid` | 541 | [ChildWait](native-operations.md#processes-threads-and-signals) |
| `write` | 1 | 64 | `write` | 463 | [FsWrite](native-operations.md#files-and-descriptors) |
| `writev` | 20 | 66 | `writev` | 468 | [FsWrite](native-operations.md#files-and-descriptors) |
