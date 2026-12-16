# Darwin host profile

Target macOS arm64. Use public SDK calls through libSystem. Treat the
[slot inventory](darwin-slots.md) as evidence for review. A kernel name
does not establish SDK availability or a stable calling convention.

## Reproduce the inventory

Pin Apple XNU at `f6217f891ac0bb64f3d375211650a4c1ff8ca1ea`.

* Read every numbered declaration in [syscalls.master](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/syscalls.master).
  Take the identifier before the first parameter list inside the braces.
  Keep all 669 declarations across slots 0 through 557. Preserve conditional
  alternatives in source order. Follow the source guards for a given build.
  Slot 0 has special indirect dispatch. Exclude it.
* Read the numbered initializers in [mach_trap_table](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/syscall_sw.c#L105).
  Keep the first argument of each of 129 macros across 128 indices.
  Index 47 has two alternatives. Skip the parallel array of strings.
* Check [arm64 dispatch](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/arm64/sleh.c#L2306-L2334)
  before interpreting an index. The [time overrides](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/arm/traps.h)
  at -3 and -4 bypass the Mach table. Reserve both for clock implementations.
  Exclude the separate platform dispatch. Mach messages, IOKit selectors
  and BSD control requests have further protocols outside these counts.

## First milestone bindings

Use the [BSD index](darwin-bindings.md) and [Mach contracts](mach-contracts.md) for all operations. The exclusions below apply to this milestone.

Follow the [shared contracts](contracts.md). The table lists relevant
kernel families for each implementation. Library versions can use
different entry points or shared time data. Reserve `nosys`, `enosys`
and `kern_invalid`. Exclude every other unlisted entry as a direct
Alunan operation, including all Mach ports and raw traps.

| Contract | Public implementation | Inventory cross-check |
| --- | --- | --- |
| Stdin, FsRead | read into caller storage | BSD 3, 396 |
| Stdout, Stderr, FsAppend | write once on a qualified descriptor | BSD 4, 397 |
| FsClose | close once | BSD 6, 399 |
| FsSync | fsync | BSD 95, fsync_nocancel |
| Grant validation | fstat and fcntl for type and status, host controls aliases | sys_fstat, sys_fstat64, sys_fcntl |
| FsOpenRead, FsOpenAppend | conditional openat below | openat, openat_nocancel |
| Entropy | [getentropy](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/getentropy.2), at most 256 bytes | BSD 500 |
| WallNow, MonoNow | [clock_gettime](https://github.com/apple-oss-distributions/Libc/blob/71bbe350ab79eef58113991d817ccc6165061a64/gen/clock_gettime.3) with CLOCK_REALTIME or CLOCK_MONOTONIC | time families including gettimeofday and Mach timebase, no direct trap required |

Read the [Apple API notes](../research/darwin-host-contracts.md) for
append, signal handling, close uncertainty and flush strength.
Require a host guarantee against fatal SIGPIPE for inherited output.
An embedding host must authorize descriptor changes before installing
F_SETNOSIGPIPE. Reject the grant if neither guarantee is available.
Map a failed close with EINTR to CloseUncertain. Retire the owner.
Keep F_FULLFSYNC outside FsSync. A future device flush requires its own
effect and an unsupported result when unavailable.

## When can the host open a path?

Default to preopened files. The [open flags](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/sys/fcntl.h)
do not establish the entire [directory contract](../adr/0029-scoped-io.md).
Enable directory grants only on a verified deployment with both flags
below and a host guarantee excluding mount changes, nested mounts and
special files throughout the granted tree. A mutable arbitrary directory
does not qualify. Comparing device numbers after opening cannot prove
which mounts the lookup traversed.

Require reliable append placement and exclusive control of descriptor
status flags for append grants, including preopened files.
Use openat relative to the grant with O_RESOLVE_BENEATH, O_NOFOLLOW_ANY,
O_CLOEXEC and either O_RDONLY or O_WRONLY with O_APPEND. Omit creation
and truncation. Validate the returned descriptor before exposing it.
Dispose of a rejected descriptor inside the open operation and preserve
any disposal error. Refuse an unverified OS version before lookup.
Do not infer runtime support from header constants.

## Acceptance

Run [the common cases](verification.md) with a preopened file first.
Verify that a host without the mount guarantee refuses the directory
grant even for a literal path. Under a qualified grant, replace a parent
with a symlink during lookup. No returned handle may reach its target.
Inject a short append and a close interruption. Check the prefix count,
one close attempt and the uncertain result. Test redirected stdout in a
child process so an unexpected SIGPIPE termination fails the test.
