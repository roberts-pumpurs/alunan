# Linux dispatch inventory

See [Linux](linux.md) for the ABI filters and binding rules. Empty cells have no selected declaration.

| Number | x86_64 | arm64 |
| --- | --- | --- |
| 0 | read | io_setup |
| 1 | write | io_destroy |
| 2 | open | io_submit |
| 3 | close | io_cancel |
| 4 | stat | io_getevents |
| 5 | fstat | setxattr |
| 6 | lstat | lsetxattr |
| 7 | poll | fsetxattr |
| 8 | lseek | getxattr |
| 9 | mmap | lgetxattr |
| 10 | mprotect | fgetxattr |
| 11 | munmap | listxattr |
| 12 | brk | llistxattr |
| 13 | rt_sigaction | flistxattr |
| 14 | rt_sigprocmask | removexattr |
| 15 | rt_sigreturn | lremovexattr |
| 16 | ioctl | fremovexattr |
| 17 | pread64 | getcwd |
| 18 | pwrite64 | lookup_dcookie (stub) |
| 19 | readv | eventfd2 |
| 20 | writev | epoll_create1 |
| 21 | access | epoll_ctl |
| 22 | pipe | epoll_pwait |
| 23 | select | dup |
| 24 | sched_yield | dup3 |
| 25 | mremap | fcntl |
| 26 | msync | inotify_init1 |
| 27 | mincore | inotify_add_watch |
| 28 | madvise | inotify_rm_watch |
| 29 | shmget | ioctl |
| 30 | shmat | ioprio_set |
| 31 | shmctl | ioprio_get |
| 32 | dup | flock |
| 33 | dup2 | mknodat |
| 34 | pause | mkdirat |
| 35 | nanosleep | unlinkat |
| 36 | getitimer | symlinkat |
| 37 | alarm | linkat |
| 38 | setitimer | renameat |
| 39 | getpid | umount2 |
| 40 | sendfile | mount |
| 41 | socket | pivot_root |
| 42 | connect | nfsservctl (stub) |
| 43 | accept | statfs |
| 44 | sendto | fstatfs |
| 45 | recvfrom | truncate |
| 46 | sendmsg | ftruncate |
| 47 | recvmsg | fallocate |
| 48 | shutdown | faccessat |
| 49 | bind | chdir |
| 50 | listen | fchdir |
| 51 | getsockname | chroot |
| 52 | getpeername | fchmod |
| 53 | socketpair | fchmodat |
| 54 | setsockopt | fchownat |
| 55 | getsockopt | fchown |
| 56 | clone | openat |
| 57 | fork | close |
| 58 | vfork | vhangup |
| 59 | execve | pipe2 |
| 60 | exit | quotactl |
| 61 | wait4 | getdents64 |
| 62 | kill | lseek |
| 63 | uname | read |
| 64 | semget | write |
| 65 | semop | readv |
| 66 | semctl | writev |
| 67 | shmdt | pread64 |
| 68 | msgget | pwrite64 |
| 69 | msgsnd | preadv |
| 70 | msgrcv | pwritev |
| 71 | msgctl | sendfile |
| 72 | fcntl | pselect6 |
| 73 | flock | ppoll |
| 74 | fsync | signalfd4 |
| 75 | fdatasync | vmsplice |
| 76 | truncate | splice |
| 77 | ftruncate | tee |
| 78 | getdents | readlinkat |
| 79 | getcwd | newfstatat |
| 80 | chdir | fstat |
| 81 | fchdir | sync |
| 82 | rename | fsync |
| 83 | mkdir | fdatasync |
| 84 | rmdir | sync_file_range |
| 85 | creat | timerfd_create |
| 86 | link | timerfd_settime |
| 87 | unlink | timerfd_gettime |
| 88 | symlink | utimensat |
| 89 | readlink | acct |
| 90 | chmod | capget |
| 91 | fchmod | capset |
| 92 | chown | personality |
| 93 | fchown | exit |
| 94 | lchown | exit_group |
| 95 | umask | waitid |
| 96 | gettimeofday | set_tid_address |
| 97 | getrlimit | unshare |
| 98 | getrusage | futex |
| 99 | sysinfo | set_robust_list |
| 100 | times | get_robust_list |
| 101 | ptrace | nanosleep |
| 102 | getuid | getitimer |
| 103 | syslog | setitimer |
| 104 | getgid | kexec_load |
| 105 | setuid | init_module |
| 106 | setgid | delete_module |
| 107 | geteuid | timer_create |
| 108 | getegid | timer_gettime |
| 109 | setpgid | timer_getoverrun |
| 110 | getppid | timer_settime |
| 111 | getpgrp | timer_delete |
| 112 | setsid | clock_settime |
| 113 | setreuid | clock_gettime |
| 114 | setregid | clock_getres |
| 115 | getgroups | clock_nanosleep |
| 116 | setgroups | syslog |
| 117 | setresuid | ptrace |
| 118 | getresuid | sched_setparam |
| 119 | setresgid | sched_setscheduler |
| 120 | getresgid | sched_getscheduler |
| 121 | getpgid | sched_getparam |
| 122 | setfsuid | sched_setaffinity |
| 123 | setfsgid | sched_getaffinity |
| 124 | getsid | sched_yield |
| 125 | capget | sched_get_priority_max |
| 126 | capset | sched_get_priority_min |
| 127 | rt_sigpending | sched_rr_get_interval |
| 128 | rt_sigtimedwait | restart_syscall |
| 129 | rt_sigqueueinfo | kill |
| 130 | rt_sigsuspend | tkill |
| 131 | sigaltstack | tgkill |
| 132 | utime | sigaltstack |
| 133 | mknod | rt_sigsuspend |
| 134 | uselib (stub) | rt_sigaction |
| 135 | personality | rt_sigprocmask |
| 136 | ustat | rt_sigpending |
| 137 | statfs | rt_sigtimedwait |
| 138 | fstatfs | rt_sigqueueinfo |
| 139 | sysfs | rt_sigreturn |
| 140 | getpriority | setpriority |
| 141 | setpriority | getpriority |
| 142 | sched_setparam | reboot |
| 143 | sched_getparam | setregid |
| 144 | sched_setscheduler | setgid |
| 145 | sched_getscheduler | setreuid |
| 146 | sched_get_priority_max | setuid |
| 147 | sched_get_priority_min | setresuid |
| 148 | sched_rr_get_interval | getresuid |
| 149 | mlock | setresgid |
| 150 | munlock | getresgid |
| 151 | mlockall | setfsuid |
| 152 | munlockall | setfsgid |
| 153 | vhangup | times |
| 154 | modify_ldt | setpgid |
| 155 | pivot_root | getpgid |
| 156 | _sysctl (stub) | getsid |
| 157 | prctl | setsid |
| 158 | arch_prctl | getgroups |
| 159 | adjtimex | setgroups |
| 160 | setrlimit | uname |
| 161 | chroot | sethostname |
| 162 | sync | setdomainname |
| 163 | acct | getrlimit |
| 164 | settimeofday | setrlimit |
| 165 | mount | getrusage |
| 166 | umount2 | umask |
| 167 | swapon | prctl |
| 168 | swapoff | getcpu |
| 169 | reboot | gettimeofday |
| 170 | sethostname | settimeofday |
| 171 | setdomainname | adjtimex |
| 172 | iopl | getpid |
| 173 | ioperm | getppid |
| 174 | create_module (stub) | getuid |
| 175 | init_module | geteuid |
| 176 | delete_module | getgid |
| 177 | get_kernel_syms (stub) | getegid |
| 178 | query_module (stub) | gettid |
| 179 | quotactl | sysinfo |
| 180 | nfsservctl (stub) | mq_open |
| 181 | getpmsg (stub) | mq_unlink |
| 182 | putpmsg (stub) | mq_timedsend |
| 183 | afs_syscall (stub) | mq_timedreceive |
| 184 | tuxcall (stub) | mq_notify |
| 185 | security (stub) | mq_getsetattr |
| 186 | gettid | msgget |
| 187 | readahead | msgctl |
| 188 | setxattr | msgrcv |
| 189 | lsetxattr | msgsnd |
| 190 | fsetxattr | semget |
| 191 | getxattr | semctl |
| 192 | lgetxattr | semtimedop |
| 193 | fgetxattr | semop |
| 194 | listxattr | shmget |
| 195 | llistxattr | shmctl |
| 196 | flistxattr | shmat |
| 197 | removexattr | shmdt |
| 198 | lremovexattr | socket |
| 199 | fremovexattr | socketpair |
| 200 | tkill | bind |
| 201 | time | listen |
| 202 | futex | accept |
| 203 | sched_setaffinity | connect |
| 204 | sched_getaffinity | getsockname |
| 205 | set_thread_area (stub) | getpeername |
| 206 | io_setup | sendto |
| 207 | io_destroy | recvfrom |
| 208 | io_getevents | setsockopt |
| 209 | io_submit | getsockopt |
| 210 | io_cancel | shutdown |
| 211 | get_thread_area (stub) | sendmsg |
| 212 | lookup_dcookie (stub) | recvmsg |
| 213 | epoll_create | readahead |
| 214 | epoll_ctl_old (stub) | brk |
| 215 | epoll_wait_old (stub) | munmap |
| 216 | remap_file_pages | mremap |
| 217 | getdents64 | add_key |
| 218 | set_tid_address | request_key |
| 219 | restart_syscall | keyctl |
| 220 | semtimedop | clone |
| 221 | fadvise64 | execve |
| 222 | timer_create | mmap |
| 223 | timer_settime | fadvise64 |
| 224 | timer_gettime | swapon |
| 225 | timer_getoverrun | swapoff |
| 226 | timer_delete | mprotect |
| 227 | clock_settime | msync |
| 228 | clock_gettime | mlock |
| 229 | clock_getres | munlock |
| 230 | clock_nanosleep | mlockall |
| 231 | exit_group | munlockall |
| 232 | epoll_wait | mincore |
| 233 | epoll_ctl | madvise |
| 234 | tgkill | remap_file_pages |
| 235 | utimes | mbind |
| 236 | vserver (stub) | get_mempolicy |
| 237 | mbind | set_mempolicy |
| 238 | set_mempolicy | migrate_pages |
| 239 | get_mempolicy | move_pages |
| 240 | mq_open | rt_tgsigqueueinfo |
| 241 | mq_unlink | perf_event_open |
| 242 | mq_timedsend | accept4 |
| 243 | mq_timedreceive | recvmmsg |
| 244 | mq_notify |  |
| 245 | mq_getsetattr |  |
| 246 | kexec_load |  |
| 247 | waitid |  |
| 248 | add_key |  |
| 249 | request_key |  |
| 250 | keyctl |  |
| 251 | ioprio_set |  |
| 252 | ioprio_get |  |
| 253 | inotify_init |  |
| 254 | inotify_add_watch |  |
| 255 | inotify_rm_watch |  |
| 256 | migrate_pages |  |
| 257 | openat |  |
| 258 | mkdirat |  |
| 259 | mknodat |  |
| 260 | fchownat | wait4 |
| 261 | futimesat | prlimit64 |
| 262 | newfstatat | fanotify_init |
| 263 | unlinkat | fanotify_mark |
| 264 | renameat | name_to_handle_at |
| 265 | linkat | open_by_handle_at |
| 266 | symlinkat | clock_adjtime |
| 267 | readlinkat | syncfs |
| 268 | fchmodat | setns |
| 269 | faccessat | sendmmsg |
| 270 | pselect6 | process_vm_readv |
| 271 | ppoll | process_vm_writev |
| 272 | unshare | kcmp |
| 273 | set_robust_list | finit_module |
| 274 | get_robust_list | sched_setattr |
| 275 | splice | sched_getattr |
| 276 | tee | renameat2 |
| 277 | sync_file_range | seccomp |
| 278 | vmsplice | getrandom |
| 279 | move_pages | memfd_create |
| 280 | utimensat | bpf |
| 281 | epoll_pwait | execveat |
| 282 | signalfd | userfaultfd |
| 283 | timerfd_create | membarrier |
| 284 | eventfd | mlock2 |
| 285 | fallocate | copy_file_range |
| 286 | timerfd_settime | preadv2 |
| 287 | timerfd_gettime | pwritev2 |
| 288 | accept4 | pkey_mprotect |
| 289 | signalfd4 | pkey_alloc |
| 290 | eventfd2 | pkey_free |
| 291 | epoll_create1 | statx |
| 292 | dup3 | io_pgetevents |
| 293 | pipe2 | rseq |
| 294 | inotify_init1 | kexec_file_load |
| 295 | preadv |  |
| 296 | pwritev |  |
| 297 | rt_tgsigqueueinfo |  |
| 298 | perf_event_open |  |
| 299 | recvmmsg |  |
| 300 | fanotify_init |  |
| 301 | fanotify_mark |  |
| 302 | prlimit64 |  |
| 303 | name_to_handle_at |  |
| 304 | open_by_handle_at |  |
| 305 | clock_adjtime |  |
| 306 | syncfs |  |
| 307 | sendmmsg |  |
| 308 | setns |  |
| 309 | getcpu |  |
| 310 | process_vm_readv |  |
| 311 | process_vm_writev |  |
| 312 | kcmp |  |
| 313 | finit_module |  |
| 314 | sched_setattr |  |
| 315 | sched_getattr |  |
| 316 | renameat2 |  |
| 317 | seccomp |  |
| 318 | getrandom |  |
| 319 | memfd_create |  |
| 320 | kexec_file_load |  |
| 321 | bpf |  |
| 322 | execveat |  |
| 323 | userfaultfd |  |
| 324 | membarrier |  |
| 325 | mlock2 |  |
| 326 | copy_file_range |  |
| 327 | preadv2 |  |
| 328 | pwritev2 |  |
| 329 | pkey_mprotect |  |
| 330 | pkey_alloc |  |
| 331 | pkey_free |  |
| 332 | statx |  |
| 333 | io_pgetevents |  |
| 334 | rseq |  |
| 335 | uretprobe |  |
| 424 | pidfd_send_signal | pidfd_send_signal |
| 425 | io_uring_setup | io_uring_setup |
| 426 | io_uring_enter | io_uring_enter |
| 427 | io_uring_register | io_uring_register |
| 428 | open_tree | open_tree |
| 429 | move_mount | move_mount |
| 430 | fsopen | fsopen |
| 431 | fsconfig | fsconfig |
| 432 | fsmount | fsmount |
| 433 | fspick | fspick |
| 434 | pidfd_open | pidfd_open |
| 435 | clone3 | clone3 |
| 436 | close_range | close_range |
| 437 | openat2 | openat2 |
| 438 | pidfd_getfd | pidfd_getfd |
| 439 | faccessat2 | faccessat2 |
| 440 | process_madvise | process_madvise |
| 441 | epoll_pwait2 | epoll_pwait2 |
| 442 | mount_setattr | mount_setattr |
| 443 | quotactl_fd | quotactl_fd |
| 444 | landlock_create_ruleset | landlock_create_ruleset |
| 445 | landlock_add_rule | landlock_add_rule |
| 446 | landlock_restrict_self | landlock_restrict_self |
| 447 | memfd_secret | memfd_secret |
| 448 | process_mrelease | process_mrelease |
| 449 | futex_waitv | futex_waitv |
| 450 | set_mempolicy_home_node | set_mempolicy_home_node |
| 451 | cachestat | cachestat |
| 452 | fchmodat2 | fchmodat2 |
| 453 | map_shadow_stack | map_shadow_stack |
| 454 | futex_wake | futex_wake |
| 455 | futex_wait | futex_wait |
| 456 | futex_requeue | futex_requeue |
| 457 | statmount | statmount |
| 458 | listmount | listmount |
| 459 | lsm_get_self_attr | lsm_get_self_attr |
| 460 | lsm_set_self_attr | lsm_set_self_attr |
| 461 | lsm_list_modules | lsm_list_modules |
| 462 | mseal | mseal |
