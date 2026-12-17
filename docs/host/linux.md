# Linux host profile

Target native x86_64 and little-endian arm64. Use Linux v6.12 as a
fixed review baseline. A distribution can disable or backport calls.
Check runtime results even when the build headers declare an operation.

## Reproduce the inventory

Read the first three columns of each non-comment declaration. Join by
number for [display](linux-slots.md) and by name for implementation.
The same integer can mean different operations.

* For [x86_64](https://github.com/torvalds/linux/blob/v6.12/arch/x86/entry/syscalls/syscall_64.tbl)
  keep 375 rows tagged common or 64. Exclude x32 and i386.
* For [arm64](https://github.com/torvalds/linux/blob/v6.12/arch/arm64/tools/syscall_64.tbl)
  follow the link to [scripts/syscall.tbl](https://github.com/torvalds/linux/blob/v6.12/scripts/syscall.tbl).
  Combine [common and 64](https://github.com/torvalds/linux/blob/v6.12/scripts/Makefile.asm-headers)
  with [renameat, rlimit and memfd_secret](https://github.com/torvalds/linux/blob/v6.12/arch/arm64/kernel/Makefile.syscalls).
  Keep 318 rows. Exclude compat.
* Mark absent entry points and explicit sys_ni_syscall as stubs.
  Preserve holes. A named handler can still be unavailable.
  For the first milestone exclude every entry outside the following table as a direct binding. See the [complete Linux index](linux-bindings.md) for later bindings.
  This includes ioctl, bpf, io_uring, shared mappings, process creation
  and all raw socket calls. No argument can select an arbitrary syscall.

## First milestone bindings

Use the system library where it supplies the contract. For openat2
use the target's symbolic syscall number and a zeroed open_how.
These are the relevant families for the [shared contracts](contracts.md).

| Contract | Family | x86_64 | arm64 |
| --- | --- | --- | --- |
| Stdin, FsRead | read | 0 | 63 |
| Stdout, Stderr, FsAppend | write | 1 | 64 |
| FsClose | close | 3 | 57 |
| FsSync | fsync | 74 | 82 |
| Grant validation only | fstat, newfstatat, fcntl | 5, 262, 72 | 80, 79, 25 |
| FsOpenRead, FsOpenAppend | openat2 | 437 | 437 |
| WallNow, MonoNow | clock_gettime | 228 | 113 |
| Entropy | getrandom | 318 | 278 |

A [vDSO](https://man7.org/linux/man-pages/man7/vdso.7.html) clock read
still requires its clock effect. A trace of syscalls alone misses it.

## Directory admission

Apply the shared path rules first. Require a host-controlled tree
excluding devices and other special files during lookup. Opening a
device can have consequences before fstat runs. For append require a
filesystem with reliable end placement. [open(2)](https://man7.org/linux/man-pages/man2/open.2.html)
describes the NFS race. A host unable to establish that property
must refuse the append grant.

Pass the directory descriptor to [openat2](https://man7.org/linux/man-pages/man2/openat2.2.html)
with RESOLVE_BENEATH, RESOLVE_NO_SYMLINKS and RESOLVE_NO_XDEV together.
Use O_CLOEXEC and O_RDONLY or O_WRONLY with O_APPEND. Leave mode zero.
Reject mount crossings including bind mounts. Check regular file type
and access mode on the result. Only the host can supply an alias policy
that prevents another owner from clearing O_APPEND.
Return Denied for EXDEV or ELOOP, Retry for a resolution race reported
as EAGAIN, Unsupported for ENOSYS. Treat EINVAL on a known valid flag
probe as Unsupported. Report unexpected EINVAL as a binding error.
Never retry by removing flags or using plain openat.

## Progress and failure

* Limit [read](https://man7.org/linux/man-pages/man2/read.2.html) and
  [write](https://man7.org/linux/man-pages/man2/write.2.html) requests
  to 0x7ffff000 bytes. Return short counts. Require a host SIGPIPE
  policy that permits observing EPIPE on pipes. Leave process signal
  policy to the launcher.
* Report [fsync](https://man7.org/linux/man-pages/man2/fsync.2.html)
  errors independently of [close](https://man7.org/linux/man-pages/man2/close.2.html).
  Never retry close, even after EINTR. A successful file sync does
  not establish durability of a directory entry.
* Use [getrandom](https://man7.org/linux/man-pages/man2/getrandom.2.html)
  with flags zero. Allow initialization to block. Require the exact
  requested count. Select CLOCK_REALTIME and CLOCK_MONOTONIC for
  [clock_gettime](https://man7.org/linux/man-pages/man3/clock_gettime.3.html).

Run [common checks](verification.md) on both ABIs. Include a bind mount
of the same filesystem under the root, a denied syscall, an unavailable
openat2 and a reused descriptor number after a close error. Check that
the new owner remains usable. A blocked syscall must never trigger a
weaker path lookup.

## Transfer checks

Run `sh tests/linux.sh` from the repository root after `cargo build --locked`.
The [script](../../tests/linux.sh) needs Zig and Docker with both Linux
architectures enabled. It builds the same [stream command](../../tests/library/streams.alu)
for aarch64 and x86_64. The command reads the clocks, fills a buffer
with random bytes and copies stdin to stdout.

How does the provider handle a slice larger than one Linux request?
Search for `io_request_size` in the [runtime](../../src/adr_0039_native_backend/runtime.c)
and [TCP provider](../../src/adr_0071_host_environments/network.c).
The [test](../../tests/library/linux-transfers.c) reserves a virtual
range two bytes longer than the limit. It replaces the system calls,
checks the address of the two-byte suffix and injects a count one byte
above the limit. That count fits the slice but exceeds the request.
The provider rejects it before advancing the pointer.

The test also returns three and five bytes for a four-byte entropy
request in separate processes. Each result produces
`RandomError.BindingError`. A second call fails without another
request. The live stream command exercises the system calls with
small buffers. The large transfers and error cases use test doubles.

Both targets passed with Zig 0.14.1, Linux 7.0.14-linuxkit and
glibc 2.41. Docker ran x86_64 under Rosetta. The script keeps assertions
enabled in optimized fault tests. It checks [nested outbound calls](../adr/0083-scoped-streams.md#nested-outbound-calls)
on the calling thread and [in suspended tasks](../adr/0147-outbound-task-streams.md).
It also checks [reverse launch cleanup](../adr/0121-directory-inputs.md#cleanup).
Opening a file inside a grant requires a separate test with working
openat2.
