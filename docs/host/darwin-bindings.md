# Darwin BSD binding index

Each row identifies one non-stub declaration. Look up the line in
[Apple's pinned syscalls.master](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/syscalls.master).
The declaration supplies native argument types and return storage.
The names below preserve XNU spelling. The contract applies after
[resource and flag selection](native.md). Conditional alternatives
and holes remain in the [slot inventory](darwin-slots.md).
All nosys and enosys variants are unavailable. Slot zero is closed
even when the platform supports indirect calls.

| Slot | XNU entry | Argument names in source order | Native return | Rule | Line |
| --- | --- | --- | --- | --- | --- |
| 1 | `exit` | rval | `void` | [ProcessExit](native-operations.md#processes-threads-and-signals) | 46 |
| 2 | `fork` | none | `int` | [ProcessClone](native-operations.md#processes-threads-and-signals) | 47 |
| 3 | `read` | fd, cbuf, nbyte | `user_ssize_t` | [FsRead](native-operations.md#files-and-descriptors) | 48 |
| 4 | `write` | fd, cbuf, nbyte | `user_ssize_t` | [FsWrite](native-operations.md#files-and-descriptors) | 49 |
| 5 | `open` | path, flags, mode | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 50 |
| 6 | `sys_close` | fd | `int` | [FsClose](native-operations.md#files-and-descriptors) | 51 |
| 7 | `wait4` | pid, status, options, rusage | `int` | [ChildWait](native-operations.md#processes-threads-and-signals) | 52 |
| 9 | `link` | path, link | `int` | [FsLink](native-operations.md#files-and-descriptors) | 54 |
| 10 | `unlink` | path | `int` | [FsRemove](native-operations.md#files-and-descriptors) | 55 |
| 12 | `sys_chdir` | path | `int` | [WorkingDirectorySet](native-operations.md#files-and-descriptors) | 57 |
| 13 | `sys_fchdir` | fd | `int` | [WorkingDirectorySet](native-operations.md#files-and-descriptors) | 58 |
| 14 | `mknod` | path, mode, dev | `int` | [FsNodeCreate](native-operations.md#files-and-descriptors) | 59 |
| 15 | `chmod` | path, mode | `int` | [FsMode](native-operations.md#files-and-descriptors) | 60 |
| 16 | `chown` | path, uid, gid | `int` | [FsOwner](native-operations.md#files-and-descriptors) | 61 |
| 18 | `getfsstat` | buf, bufsize, flags | `int` | [VolumeInspect](native-operations.md#files-and-descriptors) | 63 |
| 20 | `getpid` | none | `int` | [ProcessIdentity](native-operations.md#identity-policy-and-administration) | 65 |
| 23 | `setuid` | uid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 68 |
| 24 | `getuid` | none | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 69 |
| 25 | `geteuid` | none | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 70 |
| 26 | `ptrace` | req, pid, addr, data | `int` | [TraceControl](native-operations.md#observation-and-diagnostics) | 71 |
| 27 | `recvmsg` | s, msg, flags | `int` | [NetReceive](native-operations.md#network-and-device-access) | 73 |
| 28 | `sendmsg` | s, msg, flags | `int` | [NetSend](native-operations.md#network-and-device-access) | 74 |
| 29 | `recvfrom` | s, buf, len, flags, from, fromlenaddr | `int` | [NetReceive](native-operations.md#network-and-device-access) | 75 |
| 30 | `accept` | s, name, anamelen | `int` | [NetAccept](native-operations.md#network-and-device-access) | 76 |
| 31 | `getpeername` | fdes, asa, alen | `int` | [NetPeer](native-operations.md#network-and-device-access) | 77 |
| 32 | `getsockname` | fdes, asa, alen | `int` | [NetLocal](native-operations.md#network-and-device-access) | 78 |
| 33 | `access` | path, flags | `int` | [FsCheck](native-operations.md#files-and-descriptors) | 87 |
| 34 | `chflags` | path, flags | `int` | [FsFlags](native-operations.md#files-and-descriptors) | 88 |
| 35 | `fchflags` | fd, flags | `int` | [FsFlags](native-operations.md#files-and-descriptors) | 89 |
| 36 | `sync` | none | `int` | [SystemSync](native-operations.md#files-and-descriptors) | 90 |
| 37 | `kill` | pid, signum, posix | `int` | [SignalSend](native-operations.md#processes-threads-and-signals) | 91 |
| 38 | `sys_crossarch_trap` | name | `int` | [RuntimeReturn](native-operations.md#processes-threads-and-signals) | 92 |
| 39 | `getppid` | none | `int` | [ProcessIdentity](native-operations.md#identity-policy-and-administration) | 93 |
| 41 | `sys_dup` | fd | `int` | [HandleDuplicate](native-operations.md#files-and-descriptors) | 95 |
| 42 | `pipe` | none | `int` | [PipeCreate](native-operations.md#pipes-messages-and-synchronization) | 96 |
| 43 | `getegid` | none | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 97 |
| 46 | `sigaction` | signum, nsa, osa | `int` | [SignalDisposition](native-operations.md#processes-threads-and-signals) | 100 |
| 47 | `getgid` | none | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 101 |
| 48 | `sigprocmask` | how, mask, omask | `int` | [SignalMask](native-operations.md#processes-threads-and-signals) | 102 |
| 49 | `getlogin` | namebuf, namelen | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 103 |
| 50 | `setlogin` | namebuf | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 104 |
| 51 | `acct` | path | `int` | [AuditSet](native-operations.md#observation-and-diagnostics) | 105 |
| 52 | `sigpending` | osv | `int` | [SignalPending](native-operations.md#processes-threads-and-signals) | 106 |
| 53 | `sigaltstack` | nss, oss | `int` | [SignalDisposition](native-operations.md#processes-threads-and-signals) | 107 |
| 54 | `ioctl` | fd, com, data | `int` | [DeviceCommand](native-operations.md#network-and-device-access) | 108 |
| 55 | `reboot` | opt, msg | `int` | [SystemRestart](native-operations.md#identity-policy-and-administration) | 109 |
| 56 | `revoke` | path | `int` | [FsRevoke](native-operations.md#files-and-descriptors) | 110 |
| 57 | `symlink` | path, link | `int` | [FsSymlink](native-operations.md#files-and-descriptors) | 111 |
| 58 | `readlink` | path, buf, count | `int` | [FsReadLink](native-operations.md#files-and-descriptors) | 112 |
| 59 | `execve` | fname, argp, envp | `int` | [Exec](native-operations.md#processes-threads-and-signals) | 113 |
| 60 | `umask` | newmask | `int` | [CreationMask](native-operations.md#files-and-descriptors) | 114 |
| 61 | `chroot` | path | `int` | [RootChange](native-operations.md#files-and-descriptors) | 115 |
| 65 | `msync` | addr, len, flags | `int` | [MapSync](native-operations.md#virtual-memory-and-sharing) | 119 |
| 66 | `vfork` | none | `int` | [ProcessClone](native-operations.md#processes-threads-and-signals) | 121 |
| 67 | `oslog_coproc_reg` | uuid, file_path, file_path_len | `int` | [LogControl](native-operations.md#observation-and-diagnostics) | 125 |
| 68 | `oslog_coproc` | buff, buff_len, type, uuid, timestamp, offset, stream_log | `int` | [LogEmit](native-operations.md#observation-and-diagnostics) | 126 |
| 73 | `munmap` | addr, len | `int` | [Unmap](native-operations.md#virtual-memory-and-sharing) | 131 |
| 74 | `mprotect` | addr, len, prot | `int` | [Protect](native-operations.md#virtual-memory-and-sharing) | 132 |
| 75 | `madvise` | addr, len, behav | `int` | [MemoryAdvice](native-operations.md#virtual-memory-and-sharing) | 133 |
| 78 | `mincore` | addr, len, vec | `int` | [MemoryInspect](native-operations.md#virtual-memory-and-sharing) | 136 |
| 79 | `getgroups` | gidsetsize, gidset | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 137 |
| 80 | `setgroups` | gidsetsize, gidset | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 138 |
| 81 | `getpgrp` | none | `int` | [ProcessIdentity](native-operations.md#identity-policy-and-administration) | 139 |
| 82 | `setpgid` | pid, pgid | `int` | [ProcessGroupSet](native-operations.md#processes-threads-and-signals) | 140 |
| 83 | `setitimer` | which, itv, oitv | `int` | [TimerSet](native-operations.md#clocks-randomness-and-timers) | 141 |
| 85 | `swapon` | none | `int` | [SwapControl](native-operations.md#virtual-memory-and-sharing) | 143 |
| 86 | `getitimer` | which, itv | `int` | [TimerRead](native-operations.md#clocks-randomness-and-timers) | 144 |
| 89 | `sys_getdtablesize` | none | `int` | [LimitRead](native-operations.md#processes-threads-and-signals) | 147 |
| 90 | `sys_dup2` | from, to | `int` | [HandleDuplicate](native-operations.md#files-and-descriptors) | 148 |
| 92 | `sys_fcntl` | fd, cmd, arg | `int` | [HandleControl](native-operations.md#files-and-descriptors) | 150 |
| 93 | `select` | nd, in, ou, ex, tv | `int` | [ReadyWait](native-operations.md#asynchronous-work-and-events) | 151 |
| 95 | `fsync` | fd | `int` | [FsSync](native-operations.md#files-and-descriptors) | 153 |
| 96 | `setpriority` | which, who, prio | `int` | [SchedulerSet](native-operations.md#processes-threads-and-signals) | 154 |
| 97 | `socket` | domain, type, protocol | `int` | [SocketCreate](native-operations.md#network-and-device-access) | 156 |
| 98 | `connect` | s, name, namelen | `int` | [NetConnect](native-operations.md#network-and-device-access) | 157 |
| 100 | `getpriority` | which, who | `int` | [SchedulerRead](native-operations.md#processes-threads-and-signals) | 163 |
| 104 | `bind` | s, name, namelen | `int` | [NetBind](native-operations.md#network-and-device-access) | 168 |
| 105 | `setsockopt` | s, level, name, val, valsize | `int` | [SocketOptionSet](native-operations.md#network-and-device-access) | 169 |
| 106 | `listen` | s, backlog | `int` | [NetListen](native-operations.md#network-and-device-access) | 170 |
| 111 | `sigsuspend` | mask | `int` | [SignalWait](native-operations.md#processes-threads-and-signals) | 180 |
| 116 | `gettimeofday` | tp, tzp, mach_absolute_time | `int` | [WallNow](native-operations.md#clocks-randomness-and-timers) | 190 |
| 117 | `getrusage` | who, rusage | `int` | [UsageRead](native-operations.md#processes-threads-and-signals) | 191 |
| 118 | `getsockopt` | s, level, name, val, avalsize | `int` | [SocketOptionRead](native-operations.md#network-and-device-access) | 193 |
| 120 | `readv` | fd, iovp, iovcnt | `user_ssize_t` | [FsRead](native-operations.md#files-and-descriptors) | 198 |
| 121 | `writev` | fd, iovp, iovcnt | `user_ssize_t` | [FsWrite](native-operations.md#files-and-descriptors) | 199 |
| 122 | `settimeofday` | tv, tzp | `int` | [ClockSet](native-operations.md#clocks-randomness-and-timers) | 200 |
| 123 | `fchown` | fd, uid, gid | `int` | [FsOwner](native-operations.md#files-and-descriptors) | 201 |
| 124 | `fchmod` | fd, mode | `int` | [FsMode](native-operations.md#files-and-descriptors) | 202 |
| 126 | `setreuid` | ruid, euid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 204 |
| 127 | `setregid` | rgid, egid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 205 |
| 128 | `rename` | from, to | `int` | [FsRename](native-operations.md#files-and-descriptors) | 206 |
| 131 | `sys_flock` | fd, how | `int` | [FsLock](native-operations.md#files-and-descriptors) | 209 |
| 132 | `mkfifo` | path, mode | `int` | [FsFifoCreate](native-operations.md#files-and-descriptors) | 210 |
| 133 | `sendto` | s, buf, len, flags, to, tolen | `int` | [NetSend](native-operations.md#network-and-device-access) | 212 |
| 134 | `shutdown` | s, how | `int` | [NetShutdown](native-operations.md#network-and-device-access) | 213 |
| 135 | `socketpair` | domain, type, protocol, rsv | `int` | [SocketPair](native-operations.md#network-and-device-access) | 214 |
| 136 | `mkdir` | path, mode | `int` | [FsMkdir](native-operations.md#files-and-descriptors) | 220 |
| 137 | `rmdir` | path | `int` | [FsRmdir](native-operations.md#files-and-descriptors) | 221 |
| 138 | `utimes` | path, tptr | `int` | [FsTimes](native-operations.md#files-and-descriptors) | 222 |
| 139 | `futimes` | fd, tptr | `int` | [FsTimes](native-operations.md#files-and-descriptors) | 223 |
| 140 | `adjtime` | delta, olddelta | `int` | [ClockAdjust](native-operations.md#clocks-randomness-and-timers) | 224 |
| 142 | `gethostuuid` | uuid_buf, timeoutp | `int` | [SystemRead](native-operations.md#identity-policy-and-administration) | 226 |
| 147 | `setsid` | none | `int` | [ProcessGroupSet](native-operations.md#processes-threads-and-signals) | 231 |
| 151 | `getpgid` | pid | `int` | [ProcessIdentity](native-operations.md#identity-policy-and-administration) | 235 |
| 152 | `setprivexec` | flag | `int` | [ProcessControl](native-operations.md#processes-threads-and-signals) | 236 |
| 153 | `pread` | fd, buf, nbyte, offset | `user_ssize_t` | [FsReadAt](native-operations.md#files-and-descriptors) | 237 |
| 154 | `pwrite` | fd, buf, nbyte, offset | `user_ssize_t` | [FsWriteAt](native-operations.md#files-and-descriptors) | 238 |
| 155 | `nfssvc` | flag, argp | `int` | [NfsControl](native-operations.md#files-and-descriptors) | 241 |
| 157 | `statfs` | path, buf | `int` | [VolumeInspect](native-operations.md#files-and-descriptors) | 247 |
| 158 | `fstatfs` | fd, buf | `int` | [VolumeInspect](native-operations.md#files-and-descriptors) | 248 |
| 159 | `unmount` | path, flags | `int` | [MountRemove](native-operations.md#files-and-descriptors) | 249 |
| 161 | `getfh` | fname, fhp | `int` | [FsExportId](native-operations.md#files-and-descriptors) | 253 |
| 164 | `funmount` | fd, flags | `int` | [MountRemove](native-operations.md#files-and-descriptors) | 260 |
| 165 | `quotactl` | path, cmd, uid, arg | `int` | [FsQuota](native-operations.md#files-and-descriptors) | 261 |
| 167 | `mount` | type, path, flags, data | `int` | [MountCreate](native-operations.md#files-and-descriptors) | 263 |
| 169 | `csops` | pid, ops, useraddr, usersize | `int` | [SigningPolicy](native-operations.md#identity-policy-and-administration) | 265 |
| 170 | `csops_audittoken` | pid, ops, useraddr, usersize, uaudittoken | `int` | [SigningPolicy](native-operations.md#identity-policy-and-administration) | 266 |
| 173 | `waitid` | idtype, id, infop, options | `int` | [ChildWait](native-operations.md#processes-threads-and-signals) | 269 |
| 177 | `kdebug_typefilter` | addr, size | `int` | [LogControl](native-operations.md#observation-and-diagnostics) | 273 |
| 178 | `kdebug_trace_string` | debugid, str_id, str | `uint64_t` | [LogEmit](native-operations.md#observation-and-diagnostics) | 274 |
| 179 | `kdebug_trace64` | code, arg1, arg2, arg3, arg4 | `int` | [LogEmit](native-operations.md#observation-and-diagnostics) | 275 |
| 180 | `kdebug_trace` | code, arg1, arg2, arg3, arg4 | `int` | [LogEmit](native-operations.md#observation-and-diagnostics) | 276 |
| 181 | `setgid` | gid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 277 |
| 182 | `setegid` | egid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 278 |
| 183 | `seteuid` | euid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 279 |
| 184 | `sigreturn` | uctx, infostyle, token | `int` | [RuntimeReturn](native-operations.md#processes-threads-and-signals) | 280 |
| 185 | `sys_panic_with_data` | uuid, addr, len, flags, msg | `int` | [ProcessTerminate](native-operations.md#processes-threads-and-signals) | 281 |
| 186 | `thread_selfcounts` | kind, buf, size | `int` | [UsageRead](native-operations.md#processes-threads-and-signals) | 282 |
| 187 | `fdatasync` | fd | `int` | [FsSyncData](native-operations.md#files-and-descriptors) | 283 |
| 188 | `stat` | path, ub | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 284 |
| 189 | `sys_fstat` | fd, ub | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 285 |
| 190 | `lstat` | path, ub | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 286 |
| 191 | `pathconf` | path, name | `int` | [FsLimits](native-operations.md#files-and-descriptors) | 287 |
| 192 | `sys_fpathconf` | fd, name | `int` | [FsLimits](native-operations.md#files-and-descriptors) | 288 |
| 194 | `getrlimit` | which, rlp | `int` | [LimitRead](native-operations.md#processes-threads-and-signals) | 290 |
| 195 | `setrlimit` | which, rlp | `int` | [LimitSet](native-operations.md#processes-threads-and-signals) | 291 |
| 196 | `getdirentries` | fd, buf, count, basep | `int` | [FsList](native-operations.md#files-and-descriptors) | 292 |
| 197 | `mmap` | addr, len, prot, flags, fd, pos | `user_addr_t` | [Map](native-operations.md#virtual-memory-and-sharing) | 293 |
| 199 | `lseek` | fd, offset, whence | `off_t` | [FsSeek](native-operations.md#files-and-descriptors) | 295 |
| 200 | `truncate` | path, length | `int` | [FsTruncate](native-operations.md#files-and-descriptors) | 296 |
| 201 | `ftruncate` | fd, length | `int` | [FsTruncate](native-operations.md#files-and-descriptors) | 297 |
| 202 | `sysctl` | name, namelen, old, oldlenp, new, newlen | `int` | [SystemControl](native-operations.md#identity-policy-and-administration) | 298 |
| 203 | `mlock` | addr, len | `int` | [MemoryPin](native-operations.md#virtual-memory-and-sharing) | 299 |
| 204 | `munlock` | addr, len | `int` | [MemoryUnpin](native-operations.md#virtual-memory-and-sharing) | 300 |
| 205 | `undelete` | path | `int` | [FsRestore](native-operations.md#files-and-descriptors) | 301 |
| 216 | `open_dprotected_np` | path, flags, class, dpflags, mode | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 324 |
| 217 | `fsgetpath_ext` | buf, bufsize, fsid, objid, options | `user_ssize_t` | [FsPath](native-operations.md#files-and-descriptors) | 325 |
| 218 | `openat_dprotected_np` | fd, path, flags, class, dpflags, mode, authfd | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 326 |
| 220 | `getattrlist` | path, alist, attributeBuffer, bufferSize, options | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 328 |
| 221 | `setattrlist` | path, alist, attributeBuffer, bufferSize, options | `int` | [FsAttributes](native-operations.md#files-and-descriptors) | 329 |
| 222 | `getdirentriesattr` | fd, alist, buffer, buffersize, count, basep, newstate, options | `int` | [FsList](native-operations.md#files-and-descriptors) | 330 |
| 223 | `exchangedata` | path1, path2, options | `int` | [FsExchange](native-operations.md#files-and-descriptors) | 331 |
| 225 | `searchfs` | path, searchblock, nummatches, scriptcode, options, state | `int` | [FsList](native-operations.md#files-and-descriptors) | 333 |
| 226 | `delete` | path | `int` | [FsRemove](native-operations.md#files-and-descriptors) | 334 |
| 227 | `copyfile` | from, to, mode, flags | `int` | [FsCopy](native-operations.md#files-and-descriptors) | 335 |
| 228 | `fgetattrlist` | fd, alist, attributeBuffer, bufferSize, options | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 336 |
| 229 | `fsetattrlist` | fd, alist, attributeBuffer, bufferSize, options | `int` | [FsAttributes](native-operations.md#files-and-descriptors) | 337 |
| 230 | `poll` | fds, nfds, timeout | `int` | [ReadyWait](native-operations.md#asynchronous-work-and-events) | 338 |
| 234 | `getxattr` | path, attrname, value, size, position, options | `user_ssize_t` | [FsXattrRead](native-operations.md#files-and-descriptors) | 342 |
| 235 | `fgetxattr` | fd, attrname, value, size, position, options | `user_ssize_t` | [FsXattrRead](native-operations.md#files-and-descriptors) | 343 |
| 236 | `setxattr` | path, attrname, value, size, position, options | `int` | [FsXattrWrite](native-operations.md#files-and-descriptors) | 344 |
| 237 | `fsetxattr` | fd, attrname, value, size, position, options | `int` | [FsXattrWrite](native-operations.md#files-and-descriptors) | 345 |
| 238 | `removexattr` | path, attrname, options | `int` | [FsXattrRemove](native-operations.md#files-and-descriptors) | 346 |
| 239 | `fremovexattr` | fd, attrname, options | `int` | [FsXattrRemove](native-operations.md#files-and-descriptors) | 347 |
| 240 | `listxattr` | path, namebuf, bufsize, options | `user_ssize_t` | [FsXattrList](native-operations.md#files-and-descriptors) | 348 |
| 241 | `flistxattr` | fd, namebuf, bufsize, options | `user_ssize_t` | [FsXattrList](native-operations.md#files-and-descriptors) | 349 |
| 242 | `fsctl` | path, cmd, data, options | `int` | [FsControl](native-operations.md#files-and-descriptors) | 350 |
| 243 | `initgroups` | gidsetsize, gidset, gmuid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 351 |
| 244 | `posix_spawn` | pid, path, adesc, argv, envp | `int` | [Spawn](native-operations.md#processes-threads-and-signals) | 352 |
| 245 | `ffsctl` | fd, cmd, data, options | `int` | [FsControl](native-operations.md#files-and-descriptors) | 353 |
| 248 | `fhopen` | u_fhp, flags | `int` | [FsOpenById](native-operations.md#files-and-descriptors) | 358 |
| 250 | `minherit` | addr, len, inherit | `int` | [MemoryInheritance](native-operations.md#virtual-memory-and-sharing) | 364 |
| 251 | `semsys` | which, a2, a3, a4, a5 | `int` | [SemaphoreControl](native-operations.md#pipes-messages-and-synchronization) | 366 |
| 252 | `msgsys` | which, a2, a3, a4, a5 | `int` | [MessageControl](native-operations.md#pipes-messages-and-synchronization) | 371 |
| 253 | `shmsys` | which, a2, a3, a4 | `int` | [SharedControl](native-operations.md#virtual-memory-and-sharing) | 376 |
| 254 | `semctl` | semid, semnum, cmd, arg | `int` | [SemaphoreControl](native-operations.md#pipes-messages-and-synchronization) | 381 |
| 255 | `semget` | key, nsems, semflg | `int` | [SemaphoreOpen](native-operations.md#pipes-messages-and-synchronization) | 382 |
| 256 | `semop` | semid, sops, nsops | `int` | [SemaphoreBatch](native-operations.md#pipes-messages-and-synchronization) | 383 |
| 258 | `msgctl` | msqid, cmd, buf | `int` | [MessageControl](native-operations.md#pipes-messages-and-synchronization) | 392 |
| 259 | `msgget` | key, msgflg | `int` | [MessageQueueOpen](native-operations.md#pipes-messages-and-synchronization) | 393 |
| 260 | `msgsnd` | msqid, msgp, msgsz, msgflg | `int` | [MessageSend](native-operations.md#pipes-messages-and-synchronization) | 394 |
| 261 | `msgrcv` | msqid, msgp, msgsz, msgtyp, msgflg | `user_ssize_t` | [MessageReceive](native-operations.md#pipes-messages-and-synchronization) | 395 |
| 262 | `shmat` | shmid, shmaddr, shmflg | `user_addr_t` | [SharedAttach](native-operations.md#virtual-memory-and-sharing) | 403 |
| 263 | `shmctl` | shmid, cmd, buf | `int` | [SharedControl](native-operations.md#virtual-memory-and-sharing) | 404 |
| 264 | `shmdt` | shmaddr | `int` | [SharedDetach](native-operations.md#virtual-memory-and-sharing) | 405 |
| 265 | `shmget` | key, size, shmflg | `int` | [SharedOpen](native-operations.md#virtual-memory-and-sharing) | 406 |
| 266 | `shm_open` | name, oflag, mode | `int` | [SharedOpen](native-operations.md#virtual-memory-and-sharing) | 413 |
| 267 | `shm_unlink` | name | `int` | [SharedRemove](native-operations.md#virtual-memory-and-sharing) | 414 |
| 268 | `sem_open` | name, oflag, mode, value | `user_addr_t` | [SemaphoreOpen](native-operations.md#pipes-messages-and-synchronization) | 415 |
| 269 | `sem_close` | sem | `int` | [SemaphoreClose](native-operations.md#pipes-messages-and-synchronization) | 416 |
| 270 | `sem_unlink` | name | `int` | [SemaphoreRemove](native-operations.md#pipes-messages-and-synchronization) | 417 |
| 271 | `sem_wait` | sem | `int` | [SemaphoreWait](native-operations.md#pipes-messages-and-synchronization) | 418 |
| 272 | `sem_trywait` | sem | `int` | [SemaphoreWait](native-operations.md#pipes-messages-and-synchronization) | 419 |
| 273 | `sem_post` | sem | `int` | [SemaphorePost](native-operations.md#pipes-messages-and-synchronization) | 420 |
| 274 | `sys_sysctlbyname` | name, namelen, old, oldlenp, new, newlen | `int` | [SystemControl](native-operations.md#identity-policy-and-administration) | 421 |
| 277 | `open_extended` | path, flags, uid, gid, mode, xsecurity | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 424 |
| 278 | `umask_extended` | newmask, xsecurity | `int` | [CreationMask](native-operations.md#files-and-descriptors) | 425 |
| 279 | `stat_extended` | path, ub, xsecurity, xsecurity_size | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 426 |
| 280 | `lstat_extended` | path, ub, xsecurity, xsecurity_size | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 427 |
| 281 | `sys_fstat_extended` | fd, ub, xsecurity, xsecurity_size | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 428 |
| 282 | `chmod_extended` | path, uid, gid, mode, xsecurity | `int` | [FsMode](native-operations.md#files-and-descriptors) | 429 |
| 283 | `fchmod_extended` | fd, uid, gid, mode, xsecurity | `int` | [FsMode](native-operations.md#files-and-descriptors) | 430 |
| 284 | `access_extended` | entries, size, results, uid | `int` | [FsCheck](native-operations.md#files-and-descriptors) | 431 |
| 285 | `sys_settid` | uid, gid | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 432 |
| 286 | `gettid` | uidp, gidp | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 433 |
| 287 | `setsgroups` | setlen, guidset | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 434 |
| 288 | `getsgroups` | setlen, guidset | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 435 |
| 289 | `setwgroups` | setlen, guidset | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 436 |
| 290 | `getwgroups` | setlen, guidset | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 437 |
| 291 | `mkfifo_extended` | path, uid, gid, mode, xsecurity | `int` | [FsFifoCreate](native-operations.md#files-and-descriptors) | 438 |
| 292 | `mkdir_extended` | path, uid, gid, mode, xsecurity | `int` | [FsMkdir](native-operations.md#files-and-descriptors) | 439 |
| 293 | `identitysvc` | opcode, message | `int` | [IdentityService](native-operations.md#identity-policy-and-administration) | 441 |
| 294 | `shared_region_check_np` | start_address | `int` | [LoaderMap](native-operations.md#virtual-memory-and-sharing) | 445 |
| 296 | `vm_pressure_monitor` | wait_for_pressure, nsecs_monitored, pages_reclaimed | `int` | [MemoryPressure](native-operations.md#virtual-memory-and-sharing) | 447 |
| 297 | `psynch_rw_longrdlock` | rwlock, lgenval, ugenval, rw_wc, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 449 |
| 298 | `psynch_rw_yieldwrlock` | rwlock, lgenval, ugenval, rw_wc, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 450 |
| 299 | `psynch_rw_downgrade` | rwlock, lgenval, ugenval, rw_wc, flags | `int` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 451 |
| 300 | `psynch_rw_upgrade` | rwlock, lgenval, ugenval, rw_wc, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 452 |
| 301 | `psynch_mutexwait` | mutex, mgen, ugen, tid, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 453 |
| 302 | `psynch_mutexdrop` | mutex, mgen, ugen, tid, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 454 |
| 303 | `psynch_cvbroad` | cv, cvlsgen, cvudgen, flags, mutex, mugen, tid | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 455 |
| 304 | `psynch_cvsignal` | cv, cvlsgen, cvugen, thread_port, mutex, mugen, tid, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 456 |
| 305 | `psynch_cvwait` | cv, cvlsgen, cvugen, mutex, mugen, flags, sec, nsec | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 457 |
| 306 | `psynch_rw_rdlock` | rwlock, lgenval, ugenval, rw_wc, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 458 |
| 307 | `psynch_rw_wrlock` | rwlock, lgenval, ugenval, rw_wc, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 459 |
| 308 | `psynch_rw_unlock` | rwlock, lgenval, ugenval, rw_wc, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 460 |
| 309 | `psynch_rw_unlock2` | rwlock, lgenval, ugenval, rw_wc, flags | `uint32_t` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 461 |
| 310 | `getsid` | pid | `int` | [ProcessIdentity](native-operations.md#identity-policy-and-administration) | 477 |
| 311 | `sys_settid_with_pid` | pid, assume | `int` | [IdentitySet](native-operations.md#identity-policy-and-administration) | 478 |
| 312 | `psynch_cvclrprepost` | cv, cvgen, cvugen, cvsgen, prepocnt, preposeq, flags | `int` | [ThreadSync](native-operations.md#pipes-messages-and-synchronization) | 480 |
| 313 | `aio_fsync` | op, aiocbp | `int` | [AsyncSync](native-operations.md#asynchronous-work-and-events) | 484 |
| 314 | `aio_return` | aiocbp | `user_ssize_t` | [AsyncTake](native-operations.md#asynchronous-work-and-events) | 485 |
| 315 | `aio_suspend` | aiocblist, nent, timeoutp | `int` | [AsyncWait](native-operations.md#asynchronous-work-and-events) | 486 |
| 316 | `aio_cancel` | fd, aiocbp | `int` | [AsyncCancel](native-operations.md#asynchronous-work-and-events) | 487 |
| 317 | `aio_error` | aiocbp | `int` | [AsyncStatus](native-operations.md#asynchronous-work-and-events) | 488 |
| 318 | `aio_read` | aiocbp | `int` | [AsyncRead](native-operations.md#asynchronous-work-and-events) | 489 |
| 319 | `aio_write` | aiocbp | `int` | [AsyncWrite](native-operations.md#asynchronous-work-and-events) | 490 |
| 320 | `lio_listio` | mode, aiocblist, nent, sigp | `int` | [AsyncSubmit](native-operations.md#asynchronous-work-and-events) | 491 |
| 322 | `iopolicysys` | cmd, arg | `int` | [SchedulerSet](native-operations.md#processes-threads-and-signals) | 493 |
| 323 | `process_policy` | scope, action, policy, policy_subtype, attrp, target_pid, target_threadid | `int` | [ProcessControl](native-operations.md#processes-threads-and-signals) | 494 |
| 324 | `mlockall` | how | `int` | [MemoryPin](native-operations.md#virtual-memory-and-sharing) | 495 |
| 325 | `munlockall` | how | `int` | [MemoryUnpin](native-operations.md#virtual-memory-and-sharing) | 496 |
| 327 | `issetugid` | none | `int` | [IdentityRead](native-operations.md#identity-policy-and-administration) | 498 |
| 328 | `__pthread_kill` | thread_port, sig | `int` | [SignalSend](native-operations.md#processes-threads-and-signals) | 499 |
| 329 | `__pthread_sigmask` | how, set, oset | `int` | [SignalMask](native-operations.md#processes-threads-and-signals) | 500 |
| 330 | `__sigwait` | set, sig | `int` | [SignalWait](native-operations.md#processes-threads-and-signals) | 501 |
| 331 | `__disable_threadsignal` | value | `int` | [SignalMask](native-operations.md#processes-threads-and-signals) | 502 |
| 332 | `__pthread_markcancel` | thread_port | `int` | [ThreadCancel](native-operations.md#processes-threads-and-signals) | 503 |
| 333 | `__pthread_canceled` | action | `int` | [ThreadCancel](native-operations.md#processes-threads-and-signals) | 504 |
| 334 | `__semwait_signal` | cond_sem, mutex_sem, timeout, relative, tv_sec, tv_nsec | `int` | [SemaphoreWait](native-operations.md#pipes-messages-and-synchronization) | 509 |
| 336 | `proc_info` | callnum, pid, flavor, arg, buffer, buffersize | `int` | [ProcessInspect](native-operations.md#processes-threads-and-signals) | 513 |
| 337 | `sendfile` | fd, s, offset, nbytes, hdtr, flags | `int` | [FsCopy](native-operations.md#files-and-descriptors) | 515 |
| 338 | `stat64` | path, ub | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 519 |
| 339 | `sys_fstat64` | fd, ub | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 520 |
| 340 | `lstat64` | path, ub | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 521 |
| 341 | `stat64_extended` | path, ub, xsecurity, xsecurity_size | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 522 |
| 342 | `lstat64_extended` | path, ub, xsecurity, xsecurity_size | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 523 |
| 343 | `sys_fstat64_extended` | fd, ub, xsecurity, xsecurity_size | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 524 |
| 344 | `getdirentries64` | fd, buf, bufsize, position | `user_ssize_t` | [FsList](native-operations.md#files-and-descriptors) | 525 |
| 345 | `statfs64` | path, buf | `int` | [VolumeInspect](native-operations.md#files-and-descriptors) | 526 |
| 346 | `fstatfs64` | fd, buf | `int` | [VolumeInspect](native-operations.md#files-and-descriptors) | 527 |
| 347 | `getfsstat64` | buf, bufsize, flags | `int` | [VolumeInspect](native-operations.md#files-and-descriptors) | 528 |
| 348 | `__pthread_chdir` | path | `int` | [WorkingDirectorySet](native-operations.md#files-and-descriptors) | 529 |
| 349 | `__pthread_fchdir` | fd | `int` | [WorkingDirectorySet](native-operations.md#files-and-descriptors) | 530 |
| 350 | `audit` | record, length | `int` | [AuditEmit](native-operations.md#observation-and-diagnostics) | 531 |
| 351 | `auditon` | cmd, data, length | `int` | [AuditSet](native-operations.md#observation-and-diagnostics) | 532 |
| 353 | `getauid` | auid | `int` | [AuditRead](native-operations.md#observation-and-diagnostics) | 534 |
| 354 | `setauid` | auid | `int` | [AuditSet](native-operations.md#observation-and-diagnostics) | 535 |
| 357 | `getaudit_addr` | auditinfo_addr, length | `int` | [AuditRead](native-operations.md#observation-and-diagnostics) | 538 |
| 358 | `setaudit_addr` | auditinfo_addr, length | `int` | [AuditSet](native-operations.md#observation-and-diagnostics) | 539 |
| 359 | `auditctl` | path | `int` | [AuditSet](native-operations.md#observation-and-diagnostics) | 540 |
| 360 | `bsdthread_create` | func, func_arg, stack, pthread, flags | `user_addr_t` | [ThreadStart](native-operations.md#processes-threads-and-signals) | 541 |
| 361 | `bsdthread_terminate` | stackaddr, freesize, port, sema_or_ulock | `int` | [ThreadExit](native-operations.md#processes-threads-and-signals) | 542 |
| 362 | `kqueue` | none | `int` | [QueueCreate](native-operations.md#asynchronous-work-and-events) | 543 |
| 363 | `kevent` | fd, changelist, nchanges, eventlist, nevents, timeout | `int` | [QueueExchange](native-operations.md#asynchronous-work-and-events) | 544 |
| 364 | `lchown` | path, owner, group | `int` | [FsOwner](native-operations.md#files-and-descriptors) | 545 |
| 366 | `bsdthread_register` | threadstart, wqthread, flags, stack_addr_hint, targetconc_ptr, dispatchqueue_offset, tsd_offset | `int` | [ThreadRegistration](native-operations.md#processes-threads-and-signals) | 547 |
| 367 | `workq_open` | none | `int` | [WorkQueue](native-operations.md#processes-threads-and-signals) | 548 |
| 368 | `workq_kernreturn` | options, item, affinity, prio | `int` | [WorkQueue](native-operations.md#processes-threads-and-signals) | 549 |
| 369 | `kevent64` | fd, changelist, nchanges, eventlist, nevents, flags, timeout | `int` | [QueueExchange](native-operations.md#asynchronous-work-and-events) | 550 |
| 372 | `thread_selfid` | none | `uint64_t` | [ProcessIdentity](native-operations.md#identity-policy-and-administration) | 553 |
| 373 | `ledger` | cmd, arg1, arg2, arg3 | `int` | [CoalitionRead](native-operations.md#processes-threads-and-signals) | 554 |
| 374 | `kevent_qos` | fd, changelist, nchanges, eventlist, nevents, data_out, data_available, flags | `int` | [QueueExchange](native-operations.md#asynchronous-work-and-events) | 555 |
| 375 | `kevent_id` | id, changelist, nchanges, eventlist, nevents, data_out, data_available, flags | `int` | [QueueExchange](native-operations.md#asynchronous-work-and-events) | 556 |
| 380 | `__mac_execve` | fname, argp, envp, mac_p | `int` | [Exec](native-operations.md#processes-threads-and-signals) | 561 |
| 381 | `__mac_syscall` | policy, call, arg | `int` | [LabelSet](native-operations.md#identity-policy-and-administration) | 563 |
| 382 | `__mac_get_file` | path_p, mac_p | `int` | [LabelRead](native-operations.md#identity-policy-and-administration) | 564 |
| 383 | `__mac_set_file` | path_p, mac_p | `int` | [LabelSet](native-operations.md#identity-policy-and-administration) | 565 |
| 384 | `__mac_get_link` | path_p, mac_p | `int` | [LabelRead](native-operations.md#identity-policy-and-administration) | 566 |
| 385 | `__mac_set_link` | path_p, mac_p | `int` | [LabelSet](native-operations.md#identity-policy-and-administration) | 567 |
| 386 | `__mac_get_proc` | mac_p | `int` | [LabelRead](native-operations.md#identity-policy-and-administration) | 568 |
| 387 | `__mac_set_proc` | mac_p | `int` | [LabelSet](native-operations.md#identity-policy-and-administration) | 569 |
| 388 | `__mac_get_fd` | fd, mac_p | `int` | [LabelRead](native-operations.md#identity-policy-and-administration) | 570 |
| 389 | `__mac_set_fd` | fd, mac_p | `int` | [LabelSet](native-operations.md#identity-policy-and-administration) | 571 |
| 390 | `__mac_get_pid` | pid, mac_p | `int` | [LabelRead](native-operations.md#identity-policy-and-administration) | 572 |
| 394 | `pselect` | nd, in, ou, ex, ts, mask | `int` | [ReadyWait](native-operations.md#asynchronous-work-and-events) | 588 |
| 395 | `pselect_nocancel` | nd, in, ou, ex, ts, mask | `int` | [ReadyWait](native-operations.md#asynchronous-work-and-events) | 589 |
| 396 | `read_nocancel` | fd, cbuf, nbyte | `user_ssize_t` | [FsRead](native-operations.md#files-and-descriptors) | 590 |
| 397 | `write_nocancel` | fd, cbuf, nbyte | `user_ssize_t` | [FsWrite](native-operations.md#files-and-descriptors) | 591 |
| 398 | `open_nocancel` | path, flags, mode | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 592 |
| 399 | `sys_close_nocancel` | fd | `int` | [FsClose](native-operations.md#files-and-descriptors) | 593 |
| 400 | `wait4_nocancel` | pid, status, options, rusage | `int` | [ChildWait](native-operations.md#processes-threads-and-signals) | 594 |
| 401 | `recvmsg_nocancel` | s, msg, flags | `int` | [NetReceive](native-operations.md#network-and-device-access) | 596 |
| 402 | `sendmsg_nocancel` | s, msg, flags | `int` | [NetSend](native-operations.md#network-and-device-access) | 597 |
| 403 | `recvfrom_nocancel` | s, buf, len, flags, from, fromlenaddr | `int` | [NetReceive](native-operations.md#network-and-device-access) | 598 |
| 404 | `accept_nocancel` | s, name, anamelen | `int` | [NetAccept](native-operations.md#network-and-device-access) | 599 |
| 405 | `msync_nocancel` | addr, len, flags | `int` | [MapSync](native-operations.md#virtual-memory-and-sharing) | 606 |
| 406 | `sys_fcntl_nocancel` | fd, cmd, arg | `int` | [HandleControl](native-operations.md#files-and-descriptors) | 607 |
| 407 | `select_nocancel` | nd, in, ou, ex, tv | `int` | [ReadyWait](native-operations.md#asynchronous-work-and-events) | 608 |
| 408 | `fsync_nocancel` | fd | `int` | [FsSync](native-operations.md#files-and-descriptors) | 609 |
| 409 | `connect_nocancel` | s, name, namelen | `int` | [NetConnect](native-operations.md#network-and-device-access) | 611 |
| 410 | `sigsuspend_nocancel` | mask | `int` | [SignalWait](native-operations.md#processes-threads-and-signals) | 615 |
| 411 | `readv_nocancel` | fd, iovp, iovcnt | `user_ssize_t` | [FsRead](native-operations.md#files-and-descriptors) | 616 |
| 412 | `writev_nocancel` | fd, iovp, iovcnt | `user_ssize_t` | [FsWrite](native-operations.md#files-and-descriptors) | 617 |
| 413 | `sendto_nocancel` | s, buf, len, flags, to, tolen | `int` | [NetSend](native-operations.md#network-and-device-access) | 619 |
| 414 | `pread_nocancel` | fd, buf, nbyte, offset | `user_ssize_t` | [FsReadAt](native-operations.md#files-and-descriptors) | 623 |
| 415 | `pwrite_nocancel` | fd, buf, nbyte, offset | `user_ssize_t` | [FsWriteAt](native-operations.md#files-and-descriptors) | 624 |
| 416 | `waitid_nocancel` | idtype, id, infop, options | `int` | [ChildWait](native-operations.md#processes-threads-and-signals) | 625 |
| 417 | `poll_nocancel` | fds, nfds, timeout | `int` | [ReadyWait](native-operations.md#asynchronous-work-and-events) | 626 |
| 418 | `msgsnd_nocancel` | msqid, msgp, msgsz, msgflg | `int` | [MessageSend](native-operations.md#pipes-messages-and-synchronization) | 628 |
| 419 | `msgrcv_nocancel` | msqid, msgp, msgsz, msgtyp, msgflg | `user_ssize_t` | [MessageReceive](native-operations.md#pipes-messages-and-synchronization) | 629 |
| 420 | `sem_wait_nocancel` | sem | `int` | [SemaphoreWait](native-operations.md#pipes-messages-and-synchronization) | 634 |
| 421 | `aio_suspend_nocancel` | aiocblist, nent, timeoutp | `int` | [AsyncWait](native-operations.md#asynchronous-work-and-events) | 635 |
| 422 | `__sigwait_nocancel` | set, sig | `int` | [SignalWait](native-operations.md#processes-threads-and-signals) | 636 |
| 423 | `__semwait_signal_nocancel` | cond_sem, mutex_sem, timeout, relative, tv_sec, tv_nsec | `int` | [SemaphoreWait](native-operations.md#pipes-messages-and-synchronization) | 637 |
| 424 | `__mac_mount` | type, path, flags, data, mac_p | `int` | [LabelSet](native-operations.md#identity-policy-and-administration) | 638 |
| 425 | `__mac_get_mount` | path, mac_p | `int` | [LabelRead](native-operations.md#identity-policy-and-administration) | 640 |
| 426 | `__mac_getfsstat` | buf, bufsize, mac, macsize, flags | `int` | [LabelRead](native-operations.md#identity-policy-and-administration) | 644 |
| 427 | `fsgetpath` | buf, bufsize, fsid, objid | `user_ssize_t` | [FsPath](native-operations.md#files-and-descriptors) | 645 |
| 428 | `audit_session_self` | none | `mach_port_name_t` | [AuditRead](native-operations.md#observation-and-diagnostics) | 646 |
| 429 | `audit_session_join` | port | `int` | [AuditSet](native-operations.md#observation-and-diagnostics) | 647 |
| 430 | `sys_fileport_makeport` | fd, portnamep | `int` | [FilePortExport](native-operations.md#files-and-descriptors) | 648 |
| 431 | `sys_fileport_makefd` | port | `int` | [FilePortImport](native-operations.md#files-and-descriptors) | 649 |
| 432 | `audit_session_port` | asid, portnamep | `int` | [AuditRead](native-operations.md#observation-and-diagnostics) | 650 |
| 433 | `pid_suspend` | pid | `int` | [ProcessSuspend](native-operations.md#processes-threads-and-signals) | 651 |
| 434 | `pid_resume` | pid | `int` | [ProcessSuspend](native-operations.md#processes-threads-and-signals) | 652 |
| 435 | `pid_hibernate` | pid | `int` | [ProcessSuspend](native-operations.md#processes-threads-and-signals) | 654 |
| 436 | `pid_shutdown_sockets` | pid, level | `int` | [ProcessDisconnect](native-operations.md#processes-threads-and-signals) | 659 |
| 439 | `kas_info` | selector, value, size | `int` | [PerformanceSample](native-operations.md#observation-and-diagnostics) | 665 |
| 440 | `memorystatus_control` | command, pid, flags, buffer, buffersize | `int` | [MemoryControl](native-operations.md#virtual-memory-and-sharing) | 667 |
| 441 | `guarded_open_np` | path, guard, guardflags, flags, mode | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 671 |
| 442 | `guarded_close_np` | fd, guard | `int` | [FsClose](native-operations.md#files-and-descriptors) | 672 |
| 443 | `guarded_kqueue_np` | guard, guardflags | `int` | [QueueCreate](native-operations.md#asynchronous-work-and-events) | 673 |
| 444 | `change_fdguard_np` | fd, guard, guardflags, nguard, nguardflags, fdflagsp | `int` | [GuardChange](native-operations.md#files-and-descriptors) | 674 |
| 445 | `usrctl` | flags | `int` | [SystemControl](native-operations.md#identity-policy-and-administration) | 675 |
| 446 | `proc_rlimit_control` | pid, flavor, arg | `int` | [LimitSet](native-operations.md#processes-threads-and-signals) | 676 |
| 447 | `connectx` | socket, endpoints, associd, flags, iov, iovcnt, len, connid | `int` | [NetConnect](native-operations.md#network-and-device-access) | 678 |
| 448 | `disconnectx` | s, aid, cid | `int` | [NetDisconnect](native-operations.md#network-and-device-access) | 679 |
| 449 | `peeloff` | s, aid | `int` | [NetDetach](native-operations.md#network-and-device-access) | 680 |
| 450 | `socket_delegate` | domain, type, protocol, epid | `int` | [SocketDelegate](native-operations.md#network-and-device-access) | 681 |
| 451 | `telemetry` | cmd, deadline, interval, leeway, arg4, arg5 | `int` | [PerformanceSample](native-operations.md#observation-and-diagnostics) | 688 |
| 452 | `proc_uuid_policy` | operation, uuid, uuidlen, flags | `int` | [ProcessControl](native-operations.md#processes-threads-and-signals) | 690 |
| 453 | `memorystatus_get_level` | level | `int` | [MemoryPressure](native-operations.md#virtual-memory-and-sharing) | 695 |
| 454 | `system_override` | timeout, flags | `int` | [SystemControl](native-operations.md#identity-policy-and-administration) | 699 |
| 455 | `vfs_purge` | none | `int` | [VfsPurge](native-operations.md#files-and-descriptors) | 700 |
| 456 | `sfi_ctl` | operation, sfi_class, time, out_time | `int` | [SchedulerSet](native-operations.md#processes-threads-and-signals) | 701 |
| 457 | `sfi_pidctl` | operation, pid, sfi_flags, out_sfi_flags | `int` | [SchedulerSet](native-operations.md#processes-threads-and-signals) | 702 |
| 458 | `coalition` | operation, cid, flags | `int` | [CoalitionSet](native-operations.md#processes-threads-and-signals) | 704 |
| 459 | `coalition_info` | flavor, cid, buffer, bufsize | `int` | [CoalitionRead](native-operations.md#processes-threads-and-signals) | 705 |
| 460 | `necp_match_policy` | parameters, parameters_size, returned_result | `int` | [NetworkPolicyQuery](native-operations.md#network-and-device-access) | 711 |
| 461 | `getattrlistbulk` | dirfd, alist, attributeBuffer, bufferSize, options | `int` | [FsList](native-operations.md#files-and-descriptors) | 715 |
| 462 | `clonefileat` | src_dirfd, src, dst_dirfd, dst, flags | `int` | [FsClone](native-operations.md#files-and-descriptors) | 716 |
| 463 | `openat` | fd, path, flags, mode | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 717 |
| 464 | `openat_nocancel` | fd, path, flags, mode | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 718 |
| 465 | `renameat` | fromfd, from, tofd, to | `int` | [FsRename](native-operations.md#files-and-descriptors) | 719 |
| 466 | `faccessat` | fd, path, amode, flag | `int` | [FsCheck](native-operations.md#files-and-descriptors) | 720 |
| 467 | `fchmodat` | fd, path, mode, flag | `int` | [FsMode](native-operations.md#files-and-descriptors) | 721 |
| 468 | `fchownat` | fd, path, uid, gid, flag | `int` | [FsOwner](native-operations.md#files-and-descriptors) | 722 |
| 469 | `fstatat` | fd, path, ub, flag | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 723 |
| 470 | `fstatat64` | fd, path, ub, flag | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 724 |
| 471 | `linkat` | fd1, path, fd2, link, flag | `int` | [FsLink](native-operations.md#files-and-descriptors) | 725 |
| 472 | `unlinkat` | fd, path, flag | `int` | [FsRemove](native-operations.md#files-and-descriptors) | 726 |
| 473 | `readlinkat` | fd, path, buf, bufsize | `int` | [FsReadLink](native-operations.md#files-and-descriptors) | 727 |
| 474 | `symlinkat` | path1, fd, path2 | `int` | [FsSymlink](native-operations.md#files-and-descriptors) | 728 |
| 475 | `mkdirat` | fd, path, mode | `int` | [FsMkdir](native-operations.md#files-and-descriptors) | 729 |
| 476 | `getattrlistat` | fd, path, alist, attributeBuffer, bufferSize, options | `int` | [FsInspect](native-operations.md#files-and-descriptors) | 730 |
| 477 | `proc_trace_log` | pid, uniqueid | `int` | [LogEmit](native-operations.md#observation-and-diagnostics) | 731 |
| 478 | `bsdthread_ctl` | cmd, arg1, arg2, arg3 | `int` | [ThreadRegistration](native-operations.md#processes-threads-and-signals) | 732 |
| 479 | `openbyid_np` | fsid, objid, oflags | `int` | [FsOpenById](native-operations.md#files-and-descriptors) | 733 |
| 480 | `recvmsg_x` | s, msgp, cnt, flags | `user_ssize_t` | [NetReceive](native-operations.md#network-and-device-access) | 735 |
| 481 | `sendmsg_x` | s, msgp, cnt, flags | `user_ssize_t` | [NetSend](native-operations.md#network-and-device-access) | 736 |
| 482 | `thread_selfusage` | none | `uint64_t` | [UsageRead](native-operations.md#processes-threads-and-signals) | 741 |
| 483 | `csrctl` | op, useraddr, usersize | `int` | [SigningPolicy](native-operations.md#identity-policy-and-administration) | 743 |
| 484 | `guarded_open_dprotected_np` | path, guard, guardflags, flags, dpclass, dpflags, mode | `int` | [FsOpen](native-operations.md#files-and-descriptors) | 747 |
| 485 | `guarded_write_np` | fd, guard, cbuf, nbyte | `user_ssize_t` | [FsWrite](native-operations.md#files-and-descriptors) | 748 |
| 486 | `guarded_pwrite_np` | fd, guard, buf, nbyte, offset | `user_ssize_t` | [FsWriteAt](native-operations.md#files-and-descriptors) | 749 |
| 487 | `guarded_writev_np` | fd, guard, iovp, iovcnt | `user_ssize_t` | [FsWrite](native-operations.md#files-and-descriptors) | 750 |
| 488 | `renameatx_np` | fromfd, from, tofd, to, flags | `int` | [FsRename](native-operations.md#files-and-descriptors) | 751 |
| 489 | `mremap_encrypted` | addr, len, cryptid, cputype, cpusubtype | `int` | [LoaderMap](native-operations.md#virtual-memory-and-sharing) | 753 |
| 490 | `netagent_trigger` | agent_uuid, agent_uuidlen | `int` | [NetworkPolicyChange](native-operations.md#network-and-device-access) | 758 |
| 491 | `stack_snapshot_with_config` | stackshot_config_version, stackshot_config, stackshot_config_size | `int` | [PerformanceSample](native-operations.md#observation-and-diagnostics) | 762 |
| 492 | `microstackshot` | tracebuf, tracebuf_size, flags | `int` | [PerformanceSample](native-operations.md#observation-and-diagnostics) | 764 |
| 493 | `grab_pgo_data` | uuid, flags, buffer, size | `user_ssize_t` | [PerformanceSample](native-operations.md#observation-and-diagnostics) | 769 |
| 494 | `persona` | operation, flags, info, id, idlen, path | `int` | [IdentityService](native-operations.md#identity-policy-and-administration) | 774 |
| 496 | `mach_eventlink_signal` | eventlink_port, signal_count | `uint64_t` | [EventSignal](native-operations.md#pipes-messages-and-synchronization) | 779 |
| 497 | `mach_eventlink_wait_until` | eventlink_port, wait_count, deadline, clock_id, option | `uint64_t` | [EventWait](native-operations.md#pipes-messages-and-synchronization) | 780 |
| 498 | `mach_eventlink_signal_wait_until` | eventlink_port, wait_count, signal_count, deadline, clock_id, option | `uint64_t` | [EventWait](native-operations.md#pipes-messages-and-synchronization) | 781 |
| 499 | `work_interval_ctl` | operation, work_interval_id, arg, len | `int` | [WorkQueue](native-operations.md#processes-threads-and-signals) | 782 |
| 500 | `getentropy` | buffer, size | `int` | [Entropy](native-operations.md#clocks-randomness-and-timers) | 783 |
| 501 | `necp_open` | flags | `int` | [NetworkPolicyOpen](native-operations.md#network-and-device-access) | 785 |
| 502 | `necp_client_action` | necp_fd, action, client_id, client_id_len, buffer, buffer_size | `int` | [NetworkPolicyChange](native-operations.md#network-and-device-access) | 786 |
| 503 | `__nexus_open` | init, init_len | `int` | [NexusCreate](native-operations.md#network-and-device-access) | 792 |
| 504 | `__nexus_register` | ctl, reg, reg_len, prov_uuid, prov_uuid_len | `int` | [NexusRegister](native-operations.md#network-and-device-access) | 793 |
| 505 | `__nexus_deregister` | ctl, prov_uuid, prov_uuid_len | `int` | [NexusRegister](native-operations.md#network-and-device-access) | 794 |
| 506 | `__nexus_create` | ctl, prov_uuid, prov_uuid_len, nx_uuid, nx_uuid_len | `int` | [NexusCreate](native-operations.md#network-and-device-access) | 795 |
| 507 | `__nexus_destroy` | ctl, nx_uuid, nx_uuid_len | `int` | [NexusDestroy](native-operations.md#network-and-device-access) | 796 |
| 508 | `__nexus_get_opt` | ctl, opt, aoptval, aoptlen | `int` | [ChannelInspect](native-operations.md#network-and-device-access) | 797 |
| 509 | `__nexus_set_opt` | ctl, opt, aoptval, optlen | `int` | [ChannelConfigure](native-operations.md#network-and-device-access) | 798 |
| 510 | `__channel_open` | init, init_len | `int` | [ChannelOpen](native-operations.md#network-and-device-access) | 799 |
| 511 | `__channel_get_info` | c, cinfo, cinfolen | `int` | [ChannelInspect](native-operations.md#network-and-device-access) | 800 |
| 512 | `__channel_sync` | c, mode, flags | `int` | [ChannelSync](native-operations.md#network-and-device-access) | 801 |
| 513 | `__channel_get_opt` | c, opt, aoptval, aoptlen | `int` | [ChannelInspect](native-operations.md#network-and-device-access) | 802 |
| 514 | `__channel_set_opt` | c, opt, aoptval, optlen | `int` | [ChannelConfigure](native-operations.md#network-and-device-access) | 803 |
| 515 | `sys_ulock_wait` | operation, addr, value, timeout | `int` | [WordWait](native-operations.md#pipes-messages-and-synchronization) | 818 |
| 516 | `sys_ulock_wake` | operation, addr, wake_value | `int` | [WordWake](native-operations.md#pipes-messages-and-synchronization) | 819 |
| 517 | `fclonefileat` | src_fd, dst_dirfd, dst, flags | `int` | [FsClone](native-operations.md#files-and-descriptors) | 820 |
| 518 | `fs_snapshot` | op, dirfd, name1, name2, data, flags | `int` | [FsSnapshot](native-operations.md#files-and-descriptors) | 821 |
| 520 | `terminate_with_payload` | pid, reason_namespace, reason_code, payload, payload_size, reason_string, reason_flags | `int` | [ProcessTerminate](native-operations.md#processes-threads-and-signals) | 823 |
| 521 | `abort_with_payload` | reason_namespace, reason_code, payload, payload_size, reason_string, reason_flags | `void` | [ProcessTerminate](native-operations.md#processes-threads-and-signals) | 824 |
| 522 | `necp_session_open` | flags | `int` | [NetworkPolicyOpen](native-operations.md#network-and-device-access) | 826 |
| 523 | `necp_session_action` | necp_fd, action, in_buffer, in_buffer_length, out_buffer, out_buffer_length | `int` | [NetworkPolicyChange](native-operations.md#network-and-device-access) | 827 |
| 524 | `setattrlistat` | fd, path, alist, attributeBuffer, bufferSize, options | `int` | [FsAttributes](native-operations.md#files-and-descriptors) | 832 |
| 525 | `net_qos_guideline` | param, param_len | `int` | [NetworkPolicyQuery](native-operations.md#network-and-device-access) | 833 |
| 526 | `fmount` | type, fd, flags, data | `int` | [MountCreate](native-operations.md#files-and-descriptors) | 834 |
| 527 | `ntp_adjtime` | tp | `int` | [ClockAdjust](native-operations.md#clocks-randomness-and-timers) | 835 |
| 528 | `ntp_gettime` | ntvp | `int` | [ClockRead](native-operations.md#clocks-randomness-and-timers) | 836 |
| 529 | `os_fault_with_payload` | reason_namespace, reason_code, payload, payload_size, reason_string, reason_flags | `int` | [LogEmit](native-operations.md#observation-and-diagnostics) | 837 |
| 530 | `kqueue_workloop_ctl` | cmd, options, addr, sz | `int` | [QueueConfigure](native-operations.md#asynchronous-work-and-events) | 838 |
| 531 | `__mach_bridge_remote_time` | local_timestamp | `uint64_t` | [ClockRead](native-operations.md#clocks-randomness-and-timers) | 839 |
| 532 | `coalition_ledger` | operation, cid, buffer, bufsize | `int` | [CoalitionRead](native-operations.md#processes-threads-and-signals) | 841 |
| 533 | `log_data` | tag, flags, buffer, size | `int` | [LogEmit](native-operations.md#observation-and-diagnostics) | 845 |
| 534 | `memorystatus_available_memory` | none | `uint64_t` | [MemoryPressure](native-operations.md#virtual-memory-and-sharing) | 846 |
| 535 | `objc_bp_assist_cfg_np` | adr, ctl | `int` | [ArchitectureControl](native-operations.md#identity-policy-and-administration) | 847 |
| 536 | `shared_region_map_and_slide_2_np` | files_count, files, mappings_count, mappings_u | `int` | [LoaderMap](native-operations.md#virtual-memory-and-sharing) | 848 |
| 537 | `pivot_root` | new_rootfs_path_before, old_rootfs_path_after | `int` | [RootChange](native-operations.md#files-and-descriptors) | 849 |
| 538 | `task_inspect_for_pid` | target_tport, pid, t | `int` | [ProcessInspect](native-operations.md#processes-threads-and-signals) | 850 |
| 539 | `task_read_for_pid` | target_tport, pid, t | `int` | [ProcessInspect](native-operations.md#processes-threads-and-signals) | 851 |
| 540 | `sys_preadv` | fd, iovp, iovcnt, offset | `user_ssize_t` | [FsReadAt](native-operations.md#files-and-descriptors) | 852 |
| 541 | `sys_pwritev` | fd, iovp, iovcnt, offset | `user_ssize_t` | [FsWriteAt](native-operations.md#files-and-descriptors) | 853 |
| 542 | `sys_preadv_nocancel` | fd, iovp, iovcnt, offset | `user_ssize_t` | [FsReadAt](native-operations.md#files-and-descriptors) | 854 |
| 543 | `sys_pwritev_nocancel` | fd, iovp, iovcnt, offset | `user_ssize_t` | [FsWriteAt](native-operations.md#files-and-descriptors) | 855 |
| 544 | `sys_ulock_wait2` | operation, addr, value, timeout, value2 | `int` | [WordWait](native-operations.md#pipes-messages-and-synchronization) | 856 |
| 545 | `proc_info_extended_id` | callnum, pid, flavor, flags, ext_id, arg, buffer, buffersize | `int` | [ProcessInspect](native-operations.md#processes-threads-and-signals) | 857 |
| 546 | `tracker_action` | action, buffer, buffer_size | `int` | [NetworkPolicyChange](native-operations.md#network-and-device-access) | 859 |
| 547 | `debug_syscall_reject` | packed_selectors | `int` | [PolicyApply](native-operations.md#identity-policy-and-administration) | 863 |
| 548 | `sys_debug_syscall_reject_config` | packed_selectors1, packed_selectors2, flags | `int` | [PolicyApply](native-operations.md#identity-policy-and-administration) | 864 |
| 549 | `graftdmg` | dmg_fd, mountdir, graft_type, gda | `int` | [ImageAttach](native-operations.md#files-and-descriptors) | 865 |
| 550 | `map_with_linking_np` | regions, region_count, link_info, link_info_size | `int` | [LoaderMap](native-operations.md#virtual-memory-and-sharing) | 866 |
| 551 | `freadlink` | fd, buf, bufsize | `int` | [FsReadLink](native-operations.md#files-and-descriptors) | 867 |
| 552 | `sys_record_system_event` | type, subsystem, event, payload | `int` | [AuditEmit](native-operations.md#observation-and-diagnostics) | 868 |
| 553 | `mkfifoat` | fd, path, mode | `int` | [FsFifoCreate](native-operations.md#files-and-descriptors) | 869 |
| 554 | `mknodat` | fd, path, mode, dev | `int` | [FsNodeCreate](native-operations.md#files-and-descriptors) | 870 |
| 555 | `ungraftdmg` | mountdir, flags | `int` | [ImageAttach](native-operations.md#files-and-descriptors) | 871 |
| 556 | `sys_coalition_policy_set` | cid, flavor, value | `int` | [CoalitionSet](native-operations.md#processes-threads-and-signals) | 873 |
| 557 | `sys_coalition_policy_get` | cid, flavor | `int` | [CoalitionRead](native-operations.md#processes-threads-and-signals) | 874 |
