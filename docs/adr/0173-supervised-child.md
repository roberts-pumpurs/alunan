# 0173. Supervise one child until it exits

Accepted for native commands on macOS and Linux.

## Question

Can a helper launch a different executable, pass a log descriptor to
the child or signal another process after the child exits?

```sh
rg -n 'runChild|SignalSend' tests/library/child.alu
rg -n 'RUN_CHILD|child operations|supervise' src/adr_0071_host_environments/mod.rs
rg -n 'child_grant|child_exec|start_child|wait_child|cancel_child' src/adr_0071_host_environments/child.c
target/debug/alunan explain --host tests/library/child.alu
```

The [declaration](../../src/adr_0071_host_environments/child.alu) lists
all three permissions. The [provider](../../src/adr_0071_host_environments/child.c)
holds the PID. Follow the launcher to learn which executable the grant
names. The program alone cannot tell you that path or who controls it.

## Decision

`std::process::runChild()` needs Spawn, ChildWait, SignalSend and Stall.
It takes no arguments. The compiler rejects direct calls to the three
provider operations and rejects the helper anywhere under a parallel
worker or connection callback. A reachable call requires an absolute
`ALUNAN_SPAWN` path at launch. A missing or relative grant stops the
command before entry. An unused import requests nothing.

The launcher must control the executable, its path and the working
directory for the life of the grant. It authorizes repeated runs of
that program with the launcher's credentials and working directory.
The child receives only its path as argv, an empty environment and
three standard streams connected to `/dev/null`. It can open resources
under its own OS permissions. This profile provides no sandbox and
does not supervise descendants. Only grant a trusted executable.

macOS uses `posix_spawn` with close-on-exec by default. On translated
x86-64 Linux, a missing executable produced the same wait status as
a program that exited with 127. Linux therefore forks on the launch
thread. In the child, mark every descriptor above 2 close-on-exec
using `/proc/self/fd`. Failure to enumerate stops the launch. A private
pipe carries one errno on setup or exec failure. Executing the program
closes the pipe. The parent waits before reading the result so shutdown
can still reach a child in setup. No Alunan code runs in the forked
copy before exec.

Successful exit returns `Ok(status)`, including nonzero status.
`ChildError.Start(errno)` reports launch failure. A terminating signal
gives `Signalled(number)`. Require the default SIGCHLD disposition,
no automatic reaping and unblocked SIGINT and SIGTERM. This keeps the
PID reserved until the parent consumes a terminal result. Retry an
interrupted wait. Between observations, wait up to 10 ms so shutdown
cannot get lost just before sleep.

Shutdown prevents a subsequent start. For a live child, request SIGKILL
once and wait for its terminal status. Report `Cancelled` on that kill.
A normal exit that wins the race keeps its status. A failed signal
request still requires waiting and can stall until the child exits.
`Signal(errno)` and `Wait(errno)` distinguish those provider failures.
There is no timeout or user-visible process handle.

## Evidence

Run `cargo test --locked supervised_child` and `sh tests/linux.sh`.
The [probe](../../tests/library/child-probe.c) checks its arguments,
environment, standard streams and a deliberately inherited descriptor.
The [driver](../../tests/library/child.py) separates a failed launch
from exits 37 and 127 and checks SIGINT and SIGTERM after the child
reports its PID. The [wait fixture](../../tests/library/child-wait.c)
interrupts the first observation and counts terminal waits.
