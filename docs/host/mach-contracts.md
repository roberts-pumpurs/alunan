# Mach contracts for macOS arm64

Can a function with `MonoNow` put its thread to sleep? Search for
`Monotonic.now` and `WaitUntil` below. The clock service can read a mark.
Sleeping needs a separate effect and a wait grant.

The first milestone exposes only the [shared requests](contracts.md#operation-list).
Use [Darwin's public clock bindings](darwin.md). All other operations
below specify future contracts. Reject them during check, build and run
until the target has a reviewed public binding. Reject direct traps even
inside a handler. A row marked **closed** has no Alunan operation, effect,
grant, accepted arguments, result or cleanup. Test each such row by
requesting its named entry and expecting a target diagnostic before any
host call. Its argument summary describes XNU only.

## Reading the inventory

Pin XNU at `f6217f891ac0bb64f3d375211650a4c1ff8ca1ea`. Compare the
[Mach inventory](darwin-slots.md#mach) with the numbered initializers in
[syscall_sw.c](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/syscall_sw.c#L105) and the argument records in
[mach_traps.h](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/mach_traps.h). Select the LP64 or arm64
branch at 47. That leaves 62 named entries and 66 `kern_invalid` slots.
Reserve every invalid slot, including 3 and 4 in the table itself.
Numbers below are positive indices except in the arm64 dispatch table.

Look up the effect and capability in the [registry](registry.md).
Unless a row gives a separate effect, use the operation name as the
effect and scope it to the grant S. For example, `PortGuard`
requires `PortGuard<S>` and the live receive owner in S. Search for the
effect to find permission, then follow the grant to the actual object.
A task name grants no task control. A port name, PID or address supplied
as an integer grants nothing.

* Each row specifies a grant, inputs and a Result success value.
  An omitted success value means Unit. Borrow grants for the call.
  Require exclusive access for mutation. Consume any owner marked for
  retirement even on failure. Give each new right, reference, mapping or
  registration one noncopyable owner. Require explicit release under the
  corresponding effect. Release unpublished outputs inside the operation
  and preserve cleanup errors alongside the primary error.
* Reject wrong scopes, kinds and moved owners statically. Check live
  object identity, permitted variants, bounds, alignment and conversions
  before dispatch. Use closed enums for flags and dispositions. Keep
  output storage private until the provider confirms the initialized
  extent. Never expose a raw pointer or retain a slice after return.
* Return InvalidInput, Denied, DeadObject, Exhausted, Interrupted,
  TimedOut or Unsupported when established. Preserve other native failures
  with their domain and code. Record committed steps on partial failure.
  If ownership or progress is uncertain, quarantine affected owners in
  the host and report UnknownProgress. Never replay a possible mutation.
  Refuse a binding that cannot contain fatal guard violations or account
  for transferred resources.
* For every future row, test a successful call and the last column with
  a controlled provider. Assert the result, native call count, remaining
  rights and outstanding mappings. Also remove the effect and substitute
  a foreign grant in separate negative cases. Both must fail before
  dispatch. These tests describe admission criteria for future bindings.

## Virtual memory

The [kernel RPC handlers](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/ipc/mach_kernelrpc.c) restrict these
fast paths to the current task. Bind the task through the grant. Use
page ranges inside the owned region. Forbid replacement of existing
mappings and executable access. Revoke all outstanding views before
changing protection, making pages purgeable or releasing a region.
Keep [allocation effects](../adr/0028-resource-effects.md) visible.

| Index and entry | Operation | Grant and arguments | Success and cleanup | Acceptance test |
| --- | --- | --- | --- | --- |
| 10 `_kernelrpc_mach_vm_allocate_trap` | VmAllocate | Local map, byte count and placement policy | Own zeroed region, release with VmRelease | Reject page rounding overflow |
| 11 `_kernelrpc_mach_vm_purgable_control_trap` | VmPurgable | Purgeable region, query or transition and state | Return observed state, require initialization after loss | Simulate discarded contents and reject stale reads |
| 12 `_kernelrpc_mach_vm_deallocate_trap` | VmRelease | Consume region with its exact base and extent | Retire mapping | Inject invalid address and prevent second release |
| 14 `_kernelrpc_mach_vm_protect_trap` | VmProtect | Region, range, current or maximum protection and access set | Update permitted views, preserve reduced maximum | Reject restoration above maximum |
| 15 `_kernelrpc_mach_vm_map_trap` | VmMap | Local map, placement, size, alignment mask, mapping policy and protection | Own anonymous region, release with VmRelease | Reject overlapping fixed placement |
| 63 `mach_vm_reclaim_update_kernel_accounting_trap` | VmReclaimAccounting | Current task's deferred reclaim registration | Return reclaimed byte count as u64, retain registration | Disable deferred reclaim and expect Unsupported |

## Port rights and notifications

Use the current task's IPC space for the [port handlers](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/ipc/mach_kernelrpc.c).
Track references separately even when XNU coalesces names. Release send,
send-once and dead-name references with PortRelease. Retire a receive
right with PortDestruct where supported. Use PortRefs for the last
reference of a port set or other eligible kind. A copied right leaves
its source live. A move consumes the source at transfer. A make
disposition borrows a receive right and creates a new reference.

| Index and entry | Operation | Grant and arguments | Success and cleanup | Acceptance test |
| --- | --- | --- | --- | --- |
| 13 `task_dyld_process_info_notify_get_trap` | DyldNotifyPorts | Local loader inspection, bounded output capacity | Return counted send owners, release each | Force insufficient capacity and publish no partial list |
| 16 `_kernelrpc_mach_port_allocate_trap` | PortAllocate | Space, permitted right kind | Own one right of that kind | Exhaust names and check no owner escapes |
| 18 `_kernelrpc_mach_port_deallocate_trap` | PortRelease | Consume one eligible reference | Retire it, preserve siblings | Release one of two equal names and use the other |
| 19 `_kernelrpc_mach_port_mod_refs_trap` | PortRefs | Space, typed right and signed delta backed by owners | Issue or consume exactly the delta in references | Reject underflow |
| 20 `_kernelrpc_mach_port_move_member_trap` | PortMove | Receive owner and optional destination set | Replace memberships, empty destination removes all | Reject a foreign set without detaching |
| 21 `_kernelrpc_mach_port_insert_right_trap` | PortInsertRight | Space, reserved destination, source and disposition | Own inserted reference, apply source disposition | Force name collision and account for source |
| 22 `_kernelrpc_mach_port_insert_member_trap` | PortJoin | Receive owner and set | Track membership until PortLeave or destruction | Reject duplicate join |
| 23 `_kernelrpc_mach_port_extract_member_trap` | PortLeave | Receive owner and set | Remove just that membership | Remove absent member and preserve other sets |
| 24 `_kernelrpc_mach_port_construct_trap` | PortConstruct | Space, options and host-held context | Own receive right and any requested send reference | Reject incompatible options |
| 25 `_kernelrpc_mach_port_destruct_trap` | PortDestruct | Consume receive owner, matching send delta and guard | Retire receive and surrendered references | Reject wrong guard before dispatch |
| 26 `mach_reply_port` | ReplyPort | Thread reply service, no input | Own reply receive right until destruction | Reject null result |
| 27 `thread_self_trap` | ThreadSelf | Current thread grant, no input | Own thread send reference | Reject dead result |
| 28 `task_self_trap` | TaskSelf | Current task grant, no input | Own task send reference | Release twice-acquired references independently |
| 29 `host_self_trap` | HostSelf | Host identity service, no input | Own host send reference | Reject null result |
| 40 `_kernelrpc_mach_port_get_attributes_trap` | PortAttributes | Right, allowed flavor and output capacity | Return typed attributes of checked length | Reject truncated flavor data |
| 41 `_kernelrpc_mach_port_guard_trap` | PortGuard | Receive owner, host guard and strictness | Bind guard until unguard or destruction | Reject second guard |
| 42 `_kernelrpc_mach_port_unguard_trap` | PortUnguard | Guarded owner and matching guard | Retire guard, retain receive owner | Reject stale guard locally |
| 50 `thread_get_special_reply_port` | SpecialReplyPort | Current thread reply service, no input | Keep special receive owner thread-bound, dispose through service | Reject use on another thread |
| 76 `_kernelrpc_mach_port_type_trap` | PortType | Space and live name owner | Return snapshot of right kinds, retain owner | Kill port after query and reject stale use |
| 77 `_kernelrpc_mach_port_request_notification_trap` | PortNotify | Right, event, sync count, optional notify right and disposition | Own registration and any returned previous right, cancel by clearing destination | Replace registration and release previous right once |

## Mach messages

One trap can carry many protocols. For each admitted request declare a
specific operation and effect per service, interface version, method and
direction. Require the matching endpoint grant plus authority for every
transferred object. A reply requires the matching outstanding request.
Deny unknown methods even on a granted port. No generic send, receive,
MIG fallback or arbitrary byte message is available to source code.

Use [message definitions](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/message.h) and the
[IPC handlers](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/ipc/mach_msg.c) to review each encoding.
The three rows share the method's effect, grant, typed input and typed
reply. Send-only success means acceptance. Receive-only success returns
the decoded message. A combined call returns the reply.

| Index and entry | Operation and native arguments | Acceptance test |
| --- | --- | --- |
| 31 `mach_msg_trap` | Method with shared buffer, options, send and receive sizes, receive name, timeout and final notification or priority word | Fail receive after successful send and count exactly one send |
| 32 `mach_msg_overwrite_trap` | Method with the same fields and separate receive buffer | Reject a reply exceeding receive capacity without exposing a prefix |
| 47 `mach_msg2_trap` | Method with data or vectors, options, header bits and send size, remote and local names, voucher and ID, descriptor count and receive name, receive size and priority, timeout | Reject inconsistent vector lengths or descriptor count |

Specify size limits, timeout policy, permitted trailers, voucher use,
descriptor kinds, dispositions and out-of-line memory ownership in the
method contract. Validate outgoing fields before transfer. Check reply
identity, lengths, alignment, counts and descriptor types before exposing
values. Test a wrong reply ID with an attached right and mapping.
Destroy unclaimed received resources exactly once, including on decode
failure. Detach accepted resources before destroying the remainder.
On send failure account for any restored rights or changed names.
On receive failure after send report SentWithoutReply. Retry only the
receive phase when the method permits it. A timeout cannot prove that
the service did no work.

## Semaphores and scheduling

Borrow [semaphore rights](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/sync_sema.c) through the call.
A successful wait acquires one permit. The caller needs signal authority
to return one. Combined operations require both grants and their own
effect. Record whether the signal committed even if the wait fails.
Use relative seconds and nanoseconds for timed waits. Reject fractions
outside 0 through 999999999. A scheduler hint promises no specific
thread will run. See [scheduler handlers](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/syscall_subr.c).

| Index and entry | Operation | Grant and arguments | Success and cleanup | Acceptance test |
| --- | --- | --- | --- | --- |
| 33 `semaphore_signal_trap` | SemaphoreSignal | Signal grant | Signal once | Destroy semaphore and expect DeadObject |
| 34 `semaphore_signal_all_trap` | SemaphoreBroadcast | Broadcast grant | Wake current waiters | Verify a later waiter gets no stored broadcast |
| 35 `semaphore_signal_thread_trap` | SemaphoreWake | Signal grant and specific thread right | Wake selected waiter | Select a nonwaiter and check no other wake |
| 36 `semaphore_wait_trap` | SemaphoreWait | Wait grant | Acquire permit | Interrupt blocked wait and check no acquisition |
| 37 `semaphore_wait_signal_trap` | SemaphoreWaitSignal | Wait and signal grants | Signal once and acquire permit | Interrupt after signal and check no replay |
| 38 `semaphore_timedwait_trap` | SemaphoreTimedWait | Wait grant and duration | Acquire permit | Zero duration with no permit returns TimedOut |
| 39 `semaphore_timedwait_signal_trap` | SemaphoreTimedWaitSignal | Wait and signal grants and duration | Signal once and acquire permit | Time out after signal and count one signal |
| 58 `pfz_exit` | closed | Runtime exit from preemption-free zone, no arguments | Kernel handles pending work on return | Reject explicit exit request |
| 59 `swtch_pri` | YieldDepressed | Scheduler grant, no effective priority input | Return scheduler boolean, end temporary priority change | Simulate no runnable peer and expect false |
| 60 `swtch` | YieldThread | Scheduler grant, no input | Return scheduler boolean | Expect false when no yield is needed |
| 61 `thread_switch` | ThreadSwitch | Scheduler grant, optional thread, option and bounded option time | Return after switch attempt, retain thread grant | Reject invalid option and time combination |

## Task inspection and vouchers

Bind PID lookups to an authorized process identity. Reject lookup if
the provider cannot exclude PID reuse across authorization and use.
See [task conversions](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/kern_proc.c) and
[voucher handling](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/ipc/ipc_voucher.c). Release returned send
references with PortRelease. Scope voucher recipes by key and command.
Require a contract for each admitted recipe and any embedded authority.

| Index and entry | Operation | Grant and arguments | Success and cleanup | Acceptance test |
| --- | --- | --- | --- | --- |
| 43 `mach_generate_activity_id` | ActivityIds | Activity service, target and positive bounded count | Return first ID of reserved range, discard unused IDs | Reject zero count and never reuse a lost range |
| 44 `task_name_for_pid` | TaskName | Inspection grant, caller task and process | Own task name send reference | Reject use as task control |
| 45 `task_for_pid` | TaskControl | Control grant, caller task and process | Own task control send reference | Deny unauthorized target without weaker fallback |
| 46 `pid_for_task` | TaskPid | Authorized task right | Return PID snapshot, retain right | Reject dead task and discard output |
| 70 `host_create_mach_voucher_trap` | VoucherCreate | Host grant and bounded typed recipes | Own voucher send reference | Reject unknown command before creation |
| 72 `mach_voucher_extract_attr_recipe_trap` | VoucherRecipe | Voucher, key and output capacity | Return checked recipe, retain voucher | Reject oversized returned length |
| 96 `debug_control_port_for_pid` | DebugControl | Debug grant, caller task and process | Own debug control send reference | Deny PID reuse and release any rejected right |

## System controls and device protocols

The [backing store handlers](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/vm/dp_backing_file.c) return
ENOTSUP for 48, 49, 52 and 53 even though the table names them.
Only the compaction flags reach a control operation at 51.
Apply the message admission rule to each
[Exclaves operation](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/exclaves.c) and
[IOKit selector](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/iokit/Kernel/IOUserClient.cpp). Neither dispatcher
grants any methods by default.

| Index and entry | Operation | Grant and arguments | Success and cleanup | Acceptance test |
| --- | --- | --- | --- | --- |
| 48 `macx_swapon` | closed | Filename, flags, size and priority | ENOTSUP | Reject even with file authority |
| 49 `macx_swapoff` | closed | Filename and flags | ENOTSUP | Reject even with file authority |
| 51 `macx_triggers` | SwapCompaction | System administration grant, enable or disable, no caller watermarks or alert port | Set system policy until changed explicitly | Reject threshold requests and conflicting flags |
| 52 `macx_backing_store_suspend` | closed | Suspend boolean | ENOTSUP | Reject both values |
| 53 `macx_backing_store_recovery` | closed | PID | ENOTSUP | Reject even for self |
| 88 `_exclaves_ctl_trap` | Per Exclaves method and effect | Resource grant, operation and flags, identifier, buffer, two sizes, offset and status storage | Decode method result, release unpublished resources | Reject unknown operation and disabled configuration |
| 100 `iokit_user_client_trap` | Per device method and effect | Typed connection grant, selector and six method-defined words | Check driver status, return typed output and release rejected outputs | Reject same selector on wrong client class |

## Clocks and timers

Use the [clock handlers](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/clock.c) and
[timer implementation](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/mk_timer.c) to distinguish a clock
read, a blocking wait and a queued notification. Use deadlines in the
timer's own clock domain. A timer owner includes its receive right.
Destroy it with TimerDestroy. Cancellation cannot recall a queued
message. Drain or distinguish pending notifications before reuse.

| Index and entry | Operation | Grant and arguments | Success and cleanup | Acceptance test |
| --- | --- | --- | --- | --- |
| 62 `clock_sleep_trap` | ClockSleep | Sleep grant, clock, relative duration or absolute seconds and nanoseconds | Return validated wake time when supplied, retain clock | Interrupt sleep and discard uninitialized wake time |
| 89 `mach_timebase_info_trap` | Monotonic.now under MonoNow | Clock service, private ratio output | Use numerator and denominator for tick conversion, return Mark | Reject zero denominator with ClockError |
| 90 `mach_wait_until_trap` | WaitUntil | Wait grant and absolute tick deadline | Return after deadline, retain grant | Interrupt and check no hidden retry |
| 91 `mk_timer_create_trap` | TimerCreate | Timer service, no input | Own disarmed timer | Reject null name |
| 92 `mk_timer_destroy_trap` | TimerDestroy | Consume timer | Retire timer and receive right | Inject failure and reject reuse |
| 93 `mk_timer_arm_trap` | TimerArm | Timer and absolute expiry | Replace deadline, retain timer | Reject mismatched clock origin |
| 94 `mk_timer_cancel_trap` | TimerCancel | Timer and private deadline output | Return previous armed deadline or none for zero, retain timer | Race expiry and account for queued message |
| 95 `mk_timer_arm_leeway_trap` | TimerArmLeeway | Timer, permitted flags, expiry and leeway | Replace deadline and tolerance, retain timer | Reject overflowing tolerance conversion |

### Separate arm64 dispatch

Check [sleh.c](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/arm64/sleh.c#L2306-L2355) before negating a
trap number. See the [time constants](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/arm/traps.h) and
[platform constant](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/arm64/proc_reg.h).

| Selector and entry | Operation and effect | Grant and arguments | Success and cleanup | Acceptance test |
| --- | --- | --- | --- | --- |
| -3 `MACH_ARM_TRAP_ABSTIME` / `handle_mach_absolute_time_trap` | Monotonic.now under MonoNow | Absolute clock service, no input | Convert ticks to Mark, retain service | Reject overflow with ClockError |
| -4 `MACH_ARM_TRAP_CONTTIME` / `handle_mach_continuous_time_trap` | Monotonic.now under MonoNow | Continuous clock service, no input | Convert ticks to Mark, retain service | Reject comparison across services |
| 0x80000000 `PLATFORM_SYSCALL_TRAP_NO` / `platform_syscall` | closed | Platform-specific selector and payload | Outside Mach table | Reject before index conversion |

These clock rows describe possible implementation steps inside a trusted
provider. Index 89 supplies a ratio alone. Keep one tick source and
origin per live service. Compute whole nanoseconds with a checked wide
product followed by division. Reject out-of-range results and decreasing
marks. Test equal marks and a product wider than 64 bits whose quotient
fits. No time override supplies Unix time. Test Wall.now separately
under WallNow with the granted realtime service and a backward wall
clock adjustment. No test requires libSystem to invoke a trap.
