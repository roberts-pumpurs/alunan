# Wave 8 baseline evidence

The [decision](../../../../docs/adr/1003-agent-baseline.md) reports each task.
Keep these files private when exporting future attempts.

The 30 top-level JSON files are version 1 outputs of
[run.py](../../run.py) at `1292b3bcb2460ccebee3565d16d5e3a218281bd8`.
The published copy omits local
worktree prefixes in diagnostics and the compiler directory in the
host record. The Alunan 04 source omits a trailing blank line.
Each file name gives the task, language and repeat. All repeats are zero.
The matching [sources](sources) directory includes the submitted code and
any retained tests. The runner rebuilt only the files selected by
`SOURCES` and supplied the original Alunan manifest and lock file.
It never ran a participant binary. The Rust files in
[08-alunan](sources/08-alunan) document an unsuccessful fallback.

## Session records

[The session table](provenance.tsv) follows `python3 -B run.py plan`.
The last column identifies the Git tree of the public export. Each export
formed a new root commit. T3 created a fresh local worktree and a new
Codex session for each attempt. The operator checked the root against
the export, ended each attempt before private evaluation and ran the
next session after evaluation. No sessions overlapped.

All 30 sessions used `gpt-6.3-astra` with high reasoning effort on the
[same arm64 Mac](host.txt). The debug compiler came from
`190c12071b3458d2682846592020a9ac6922f2f4`. Its SHA-256 stayed fixed.
The compiler sources and Cargo inputs matched the kit revision.
The operator used the same unprivileged account throughout.

Only the launcher path varied in the [instructions](instructions.txt).
Each launcher started a shell with an empty environment, a private home,
temporary directory and Go cache, and the same tool paths. It disabled
Go proxies, telemetry and user settings and selected the local toolchain.
The 30-minute limit came from the instructions. The operator verified
each duration from the log. No external timer stopped a session.

The worktrees shared a Git object store. Instructions and command review
limited access to other files, Git and networks outside loopback. The OS
did not enforce those limits. The recorded commands used the launchers.
Several Alunan sessions looked for library files near the compiler.
On task 01 the participant searched the binary for embedded standard
library declarations and saw unrelated strings too. The logs showed no
access to the private checks, other attempts or project history.
The logs cannot rule out every access.

## Measurement limits

* Elapsed time runs from T3 session start, the proxy for prompt delivery,
  to the last submitted source edit. Subtract the UTC start from the
  source modification time in Unix nanoseconds and truncate to whole
  milliseconds. This excludes later tests and reporting. Task 08 Alunan
  rewrote the starter with its original contents. Its time ends at that
  write. Only passing rows measure time to a correct submission.
* Compiler counts come from command logs. They include failed invocations,
  checks inside loops and test program builds. They exclude help, versions,
  formatting, lint, dumps, running a compiled binary and private rebuilds.
  For example, Alunan 01 made 1,697 checks, 12 builds and 13 test calls.
  Alunan 08 made 3,712 checks, four Alunan builds and six Rust compiler
  or Cargo calls. One nested loop stopped at its first check after a shell
  error. Alunan 09 has a null count because T3 truncated a probe loop.
  The provider supplied no session token totals.
* A first build requests an executable. A diagnostic can precede that
  build or come from a later test. The repair diff ends at the first
  recheck that cleared that error, even if a different error followed.
  In the [original Rust 03 row](03-rust-0.json) the operator copied the
  start of the command into `first_diagnostic` by mistake. The
  [corrected observations](corrections/03-rust-observations.json)
  replace only that field with the compiler message from the same log.
  The test compiled from stdin could not resolve a relative fixture path.
* Codex hit its usage limit during final testing of Alunan 09. The last
  source passed the private rebuild and checks. The participant never
  reported completion. The round resumed on December 20 with Rust 09.
  Host load varied over the round. Each task has one sample per language.
