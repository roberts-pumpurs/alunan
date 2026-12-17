# 0406. Run two granted tools on the launch thread

## Question

Can the first build job run if the launcher denies the second job's
arguments? Which stdout belongs to the first job if it finishes last?

```sh
rg -n 'runToolPair|first|second' tests/library/tool-pair.alu
rg -n 'RunToolPair|ToolPairOutput|capturePair' src/adr_0071_host_environments/child.alu
rg -n 'Spawn_capturePair|tool_grant|stopping|waitpid' src/adr_0071_host_environments/child.c
target/debug/alunan explain --host tests/library/tool-pair.alu
```

The [caller](../../tests/library/tool-pair.alu) chooses the two jobs.
Follow each group of five arguments to find the tool identifier, argument
list, environment, stdout buffer and stderr buffer. The launcher supplies
the paths and grants. To find the actual executables, look up both
identifiers in the launcher's environment.

## Decision

`std::process::runToolPair` takes the arguments of
[`runTool`](0402-granted-tools.md) twice. A caller can use the same
executable with different arguments. The four mutable buffers must be
disjoint. The call borrows them until the launch thread has reaped both
direct children. A worker cannot supervise children.

The fixed pair lets the launch thread poll four streams without a
worker thread or a public process handle. The scheduler must choose
two independent jobs before the call. It cannot refill a slot as soon
as one child exits. Use `runTool` when only one job is ready.

A reachable call requires `Spawn`, `ChildWait`, `SignalSend` and `Stall`.
The launcher must set both `ALUNAN_TOOLS=1` and
`ALUNAN_PARALLEL_TOOLS=1`. A program that calls only `runTool` needs
no parallel grant. Each identifier still requires its own
`ALUNAN_TOOL_<id>` absolute path. Arguments require
`ALUNAN_ARGV_<id>=all`. Environment entries require `ALUNAN_ENV_<id>=all`.
The provider validates both requests before it starts either job.
A malformed or denied second request leaves the first job unstarted.

## Results and failures

The result is `Result<ToolPairOutput, ToolError>`. Unpack a successful
result with `let { first, second } = move pair;`. The two `ToolOutput`
records follow argument order. A nonzero exit, including 127, leaves
the other job running. The provider keeps draining each pipe when its
buffer fills. A truncation flag means the provider discarded at least
one byte from that stream.

The OS can reject a launch after both requests pass validation. If the
second launch fails, the first job may already have changed files.
On Linux the supervisor can launch both children before it learns
that the first `execve` failed. A launch failure, terminating signal or
capture error stops the live sibling. The provider reaps the children
it started and returns one error for the pair. A failed launch gives
`ToolError.Child(ChildError.Start(...))`. The caller cannot tell which
job failed from the error alone. Treat all four buffers as partial on
error.

Shutdown stops further launches once the provider observes the signal.
It requests SIGKILL for each live direct child. As with `runTool`, a
failed kill can block the wait. There is no process group or timeout.
Only grant tools that leave no descendants holding pipe writers.

## Evidence

Run `cargo test --locked --test packages supervised_child` on macOS and
`sh tests/linux.sh` for arm64 and x86-64 Linux. Each
[probe](../../tests/library/tool-probe.c) writes 2 MiB to each stream
and one extra byte to stderr. Both probes then open opposite ends of
the same FIFO. A sequential launch cannot complete the handshake.
The reader waits for the writer to exit. The
[provider test](../../tests/library/tool-provider.c) swaps these roles
and checks statuses, byte counts, contents and truncation in both orders.

The test counts launches and terminal waits and compares open
descriptors across each call. It injects shutdown between launches,
exhausts descriptors during setup and fails the second launch while
the first child writes. `python3 tests/native-imports.py` checks that
a command restricted to `runChild` rejects a substituted capture binary.
