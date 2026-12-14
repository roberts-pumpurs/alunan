# 0038. Let each compiler command run independently

Status: Proposed

## Context

An agent checks out another branch while an editor still shows the old
`matches`. Which definition does a terminal build use?

```sh
rg -n 'fn matches|matches\(|validPattern' examples/grep.alu
```

Follow both callers in the saved file. A prefix edit changes which
lines grep prints and which patterns it accepts. A reader cannot tell
from this search whether a watcher missed a save or an editor holds
an unsaved buffer. The command should give the answer a clean build
of the saved checkout would give.

## Proposal

A normal check, build or test starts a process, reads the saved project,
reports the result and exits. It neither starts nor contacts a background
compiler. Use the [same incremental queries](0037-incremental-compilation.md)
for every mode. Keep the first prototype's results in memory for the
duration of the command.

### Let the caller choose a longer session

A foreground watch command can keep its own Salsa database across saves.
It starts with a check. Stopping it releases its memory. No other command
waits for it. A future editor integration can keep unsaved text in its own
session. Never publish results for unsaved text to the CLI cache.

Treat a file event as a reason to check the current files. After a branch
switch, refresh the set of inputs, including additions, deletions and
configuration. Discard superseded results. If the watcher loses track of
changes, rescan or report that it stopped. A missed event can still leave
the watch display stale. An independent check gives a way to verify it.

These are possible command spellings.

```sh
alunan check
alunan check --watch
alunan check --no-cache
```

The last command would bypass disk reads and writes. It still shares
work inside a single invocation. It needs no running service or cleanup
step.

### Save work across commands only when it pays

Start with a measured candidate such as a successful
[refinement check](0034-general-refinements.md). Include the checked
body, all contracts and predicate implementations the check read,
target arithmetic, settings, checker version and cache format version.
Use stable input identities across processes. A session's numeric
declaration IDs can refer to different definitions in another process.

Keep derived files local to the checkout and disposable. Validate
entries against current inputs. Treat missing, incomplete, incompatible
or unreadable entries as misses. Publish complete entries atomically.
A competing writer or a read-only cache must still allow a check to
finish. Give each worktree independent storage. Explain hits, misses
and disabled writes in the [query trace](0037-incremental-compilation.md).

The [session experiment](../research/compiler-sessions.md) found no
speed benefit from saving the small grep model to disk. Leave the file
format and the choice of which results to save open. Benchmark complete
commands before adding persistence to the compiler.

## Consequences and checks

A standalone invocation pays startup cost each time. Editors and
watchers can duplicate work and memory. A shared daemon could reduce
that duplication, but would require clients to agree on the workspace,
compiler version, input revision and recovery when the daemon hangs.

- Stop or suspend a watcher. A new command must still report a hidden
  write and exit with an error. Make the saved and unsaved versions
  disagree and check that each client reports its own version.
- Switch between two branches and back. Include a deleted import and
  an edit that preserves file size and modification time. Compare
  diagnostics, exit status and output with a clean check each time.
- Run two agents against one checkout and against separate worktrees.
  Interrupt a cache write. Repeat with no write access and after a
  compiler upgrade. No test should need a cache reset.
- Compare fresh processes with and without disk reuse and a foreground
  watch session. Include startup, validation, writes, peak memory and
  time to the first correct diagnostic after a save.
