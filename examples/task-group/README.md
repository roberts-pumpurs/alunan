# Join a group of tasks

```alu
let result = handle (handle group(1000, alloc) with Events(&mut turn))
    with Work(&mut calls, &mut releases);
let Ok(report) = move result else { return 1; };
if report.cancelled || report.failed || report.drainFailed || report.cleanupFailed {
    return 2;
}
```

The [caller](tests/caller/src/main.alu) runs 1,000 tasks on one thread.
Task 998 yields. Task 999 sleeps until the source wakes it. The caller
checks all 1,002 turns and the order of all 1,000 cleanups.

Add this dependency to a sibling package.

```toml
[dependencies]
task_group = { path = "../task-group" }
```

## Supply work and readiness separately

```alu
pub effect Source {
    fn wait(block: Bool) -> Result<usize, ReadError>;
}

pub effect Children {
    fn resume(slot: usize) -> Turn;
    fn drain(slot: usize) -> Bool;
    fn cleanup(slot: usize, reason: Exit) -> Bool;
}
```

The [group](src/lib.alu) grows a `Sequence` with the caller's allocator
before the first turn. Allocation failure starts no work. Membership stays
fixed until join. An empty group skips the handlers.

Each round calls `wait` once. When `block` is false, return immediately.
Return `Ok(0)` for no event or `Ok(slot + 1)` to wake one child.
An out-of-range event fails the group. A wake for a finished child has no
effect. Each ready child runs once in slot order. A round scans the group
even if only one task wakes.

| Result of resume | Next action |
| --- | --- |
| `Turn.Yield` | Run again next round. |
| `Turn.Park` | Wait for a wake. Cancellation can go straight to cleanup. |
| `Turn.Drain` | Wait for a wake. Cancellation must call drain before cleanup. |
| `Turn.Done` | Clean up with `Exit.Completed`. |
| `Turn.Failed` | Clean up with `Exit.Failed` and cancel siblings. |

## Cancel while a write is in flight

```alu
if slot == 0 { return Turn.Drain; }
if slot == 1 && trace.fail { return Turn.Failed; }
Turn.Park
```

After a partial write, keep the offset in the handler. On a normal wake,
resume at that offset. If cancelled, `drain` must settle the outstanding
operation or account for an uncertain result. Restarting from byte zero
can duplicate output. Alunan checks that the handler supplies the methods.
The handler author decides whether the operation is safe to abandon.

Returning `Err(ReadError.Cancelled)` from the source cancels the group.
Other source errors and failed cleanup also stop new turns. The group
visits every remaining child, including those still awaiting their first
turn. It calls `cleanup(slot, Exit.Cancelled)` even if `drain` failed.
The report records failures independently. Handlers must return for join
to finish. There is no preemption.

## Run with real workers

```sh
python3 -B verify.py ../../target/debug/alunan --probe
```

The [TCP driver](tests/driver/src/main.alu) uses a private fixed arena,
a 40 ms timer and a signal from a second OS thread. The peer sends a byte
while the driver waits for those events. The optional development probe
checks that the signal descriptor became readable in a socket poll.
Use at least two CPUs. The [verifier](verify.py) supplies the threads
and loopback listener grants.
