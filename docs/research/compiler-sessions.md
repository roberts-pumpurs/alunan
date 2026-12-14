# Does grep need a compiler that stays open?

A command can remember work in files after it exits. An editor or
watch command can keep work in memory. A separate service can also
share that memory between commands. Each choice changes what a user
has to do when two builds disagree.

## What other tools ask of the user

[Unison's codebase manager](https://www.unison-lang.org/docs/tour/_scratch-files/)
checks a scratch file on save. Updating the codebase is a separate
action. Alunan already chose [source files in Git](../adr/0000-first-compiler.md).
Even with a watcher, saving a file is enough to change what the next
command compiles.

[TypeScript](https://www.typescriptlang.org/tsconfig/incremental.html)
can save project information in disposable build files.
[Go](https://pkg.go.dev/cmd/go#hdr-Build_and_test_caching) supports
concurrent commands using its cache. Its `gocacheverify=1` debugging
option rebuilds and compares answers. That comparison would help track
down a stale proof in Alunan.

[Zig 0.15.1](https://ziglang.org/download/0.15.1/release-notes.html)
paired an explicit watch command with incremental compilation. Its
release notes describe a macOS bug where the previous watcher missed
edits with common editors. A watch process can hold the right answer
for an older revision.

[Roslyn](https://github.com/dotnet/roslyn/blob/main/docs/compilers/Compiler%20Server.md)
can share a compiler server and fall back to standalone compilation.
It saves the cost of just-in-time compilation and loading metadata.
A native Rust compiler has a different startup profile.
[Gradle](https://docs.gradle.org/current/userguide/gradle_daemon.html)
documents how differing Java versions can start multiple daemons and
how to stop them during troubleshooting. A shared service adds another
place to look when a build misbehaves.

## Three ways to run the same Rust program

The [driver](incremental/sessions.py) sends edits to the
[seven-query grep model](incremental-compilation.md). The
[Rust process](incremental/sessions.rs) receives the current definition
as a choice of three fixtures. Every response must agree with the
expected output or diagnostic.

| Mode | What the timer includes | Unchanged | Alternating matcher bodies |
| --- | --- | ---: | ---: |
| Fresh command | Launch, run queries, reply and exit | 2.046 ms | 2.097 ms |
| Disk snapshot | Same, plus restore and any snapshot replacement | 2.069 ms | 2.306 ms |
| Open process | Send a request and read the reply over existing pipes | 0.021 ms | 0.022 ms |

Medians of 101 requests per cell after 10 warmups. The driver rotates
the order of the three modes. The run used an Apple M4 Pro, macOS
27.2.1, rustc 1.96.1, Salsa 0.28.7 and Python 3.14.6. Both fresh
modes use an already built release executable. The open process
excludes its initial launch. The experiment has no file watcher,
client discovery, Alunan parser, solver or native code generator.

For this workload, keeping a process open saved about two milliseconds
per request. That includes process and pipe overhead in the Python
driver. It gives no estimate of the time an editor would wait after
a save. A shared daemon would also need a client to contact it.

## What survived a restart

An unchanged disk request executed zero queries. Loading the 1,116-byte
snapshot still took enough work that the command showed no speedup
over running all seven queries. A switch to prefix matching and back
ran seven queries per edit on disk and five in the open process.
The open process retained the separate signature result. The disk
snapshot stored the input, three checks and two evaluations. It omitted
the body and signature queries, so a body edit invalidated both caller
checks on disk.

I first marked all seven queries for persistence. In this model, a
fresh process could restore an unchanged snapshot. Changing the matcher
after restore panicked in Salsa 0.28.7 during dependency validation.
To reproduce that variant, add `persist` to the tracked attributes on
`body` and `signature` in [edits.rs](incremental/edits.rs), rebuild and
run the driver. The checked-in version omits those two intermediate
results. This experiment leaves the cause of the panic open.

The driver also tested an undeclared diagnostic write, restoration of
the original definition, a missing snapshot, a wrong header and a
truncated snapshot. It suspended the open process, checked both
standalone modes, killed the process and checked again. All returned
the expected answers. The driver models branch changes by swapping
inputs. It uses a private temporary directory and a single disk writer.
Concurrent publication and actual Git switches remain untested.

## Reproduce on macOS or Linux

```sh
cd docs/research/incremental
cargo test --locked
cargo build --release --locked
python3 sessions.py
```
