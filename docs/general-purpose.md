# Building everyday applications in Alunan

Use the [roadmap](roadmap.md#general-purpose-language-milestones) to
choose the next application. Start with a real caller that the current
compiler rejects or makes difficult to express. Keep the failing example
and turn it into an acceptance test. A library feature is ready when
another package can use it without a private compiler exception.

Every crate starts with [core](adr/0070-core-by-default.md). Declare
allocation, foreign execution and host authority at the call boundary.
Test the missing grant as well as success. Compare the interpreter with
native code wherever both support the operation. For native services,
observe the actual files, processes or peers. Test cleanup on error.
Use [source searches](adr/0008-source-readability.md) in each decision
record to connect the caller, declaration and implementation.

## Wave 1. Search a real checkout

Build a standalone Alunan package at `examples/search`. A developer should
be able to search this repository for `openChecked`, follow the reported
locations and use the same command in a script. Start with a literal byte
pattern. Define the policy for binary files, links and ignored files
before comparing results. Keep the [streaming pilot](../examples/stream.alu)
as a small regression case.

The following work can proceed in parallel. Each row owns an independent
package, library, command or part of the type checker. The decision numbers
reserve space for new contracts. They do not require a separate decision
for every change.

| Workstream | First usable result | Acceptance and dependencies |
| --- | --- | --- |
| Generic types, 0300 to 0309 | Define an ordinary generic record and a function that returns one of its fields. | Instantiate the same definition with distinct types across modules. Reject a mixed instantiation at the caller. Preserve ownership and concrete layouts. |
| Collections and text, 0310 to 0319 | Split and trim borrowed byte views and render file locations into caller storage. | Check empty fields, UTF-8 byte offsets, invalid bytes and short output buffers. Use the generic type work for a growable sequence of match records once available. |
| Filesystem, 0320 to 0329 | Traverse below the [two-level walk](adr/0189-directory-walk.md) and read matching files under one explicit root. | Cover deep trees, small buffers, links, vanished files, cancellation and closed handles. Listing a name never grants a read. |
| Search CLI, 0330 to 0339 | Match stdin and granted files and print path, line and matching text. | Test matches across input chunks, a final partial line, multiple files and distinct statuses for match, no match and error. Add recursive input as the filesystem work lands. |
| Test command, 0340 to 0349 | Run Alunan tests with `alunan test` in a package and a workspace. | Discover, select and report individual tests. Show the failing assertion and source location. Fail on compile errors, missing authority or a failing required proof before running the affected tests. |
| Formatter, 0350 to 0359 | Format source and check it without writing via `alunan fmt --check`. | Format twice and compare bytes. Preserve comments, literals, moves and lint expectations. A parse error must leave the file intact. |
| Rust compatibility, 0360 to 0369 | Use a reviewed Rust byte regex on a pattern supplied by the caller. | Distinguish invalid syntax, no match and a match at offset zero. Check offline locked builds, typed errors, denied imports and cleanup. The literal search path needs no Rust runtime. |

### Search release check

1. Build the locked package. Search a generated tree and a snapshot of
   this repository. Compare paths, line numbers, matched bytes and status
   with `rg` for the supported common options. Record the command lines
   and fixture revision. Check the no-match and unreadable-file cases.
2. Add glob and ignore rules, regex selection, Unicode handling, terminal
   color and machine-readable JSON output. Test nested ignore rules and
   stable output when worker completion order changes. Keep invalid file
   name bytes distinguishable.
3. Compare one worker and several workers on the same tree. Bound queued
   data and open files. Interrupt a search with a slow output reader and
   verify that all workers join and release their resources. Report elapsed
   time and peak memory separately from correctness.
4. Run the package tests and format check on the search package. Record
   any unsupported features explicitly. An individual workstream can
   finish before these integrated checks pass.

### Literal search baseline

Use this snapshot for the first comparison. It contains 1,673 regular
files, including hidden files. None contains a NUL byte. Run the Alunan
command on the same extracted directory with a read grant for that root.
Keep the output files outside the directory.

```sh
work=$(mktemp -d) || exit 2
tree="$work/tree"
mkdir "$tree" || exit 2
git archive 2969554b928b2f01bb2112f06f0926d08a897505 | tar -xf - -C "$tree"
(
    cd "$tree" || exit 2
    rg --no-config --hidden --no-ignore --sort path --color never --no-heading -nHF -- openChecked .
) > "$work/expected.txt"
```

Ripgrep 16.0.0 and an independent byte scan agreed on 41 matching lines
in 15 files, exit 0. Compare all 3,877 output bytes, including the `./`
path prefix, one-based line numbers and final newline. With `-g '*.alu'`
before `--`, 10 lines in six files match. Replacing the pattern with
`absent-pattern-2969554-zz` gives empty output and exit 1. These are
reference results. Check binary files, links and denied reads separately
in the generated tree.

## Wave 2. Run the build

Implement a task runner that reads TOML, resolves dependencies and runs
the project's own build and verification commands. Accept an explicit
environment and executable grants. Capture both output streams and
propagate exit status. Test parallel jobs with bounded output, cancellation,
a failed prerequisite, duplicate edges and a cycle. Edit an input and
check that only affected tasks rerun. A changed tool or configuration
must invalidate the relevant result.

Divide the work among typed TOML decoding, a dependency graph, process
pipes, scheduling and a command package. Generalize type parameters to
trait constraints and associated types. Use the graph to drive payload
enums, recursive data, vectors, maps, sets, queues, ordered maps and
sorting. Use actual collection operations to drive closure captures,
generic iterators, `map`, `filter`, `fold`, `zip` and `collect`. Exercise
formatting, interpolation and parsing on task diagnostics. Verify that a
cancelled queued job cannot start and that dependencies succeeded before
launch. Extract the scheduler from the program that runs the jobs.

## Wave 3. Fetch a document

Build a command that resolves a name, streams HTTP/1.1 requests and
responses, and checks HTTPS peer identity with explicit trust inputs.
Evaluate an established Rust TLS library through the bridge. Test a
wrong name, an untrusted issuer and a redirect outside the destination
grant before sending application data to the new peer. Check uploads,
connection reuse, partial responses, timeouts and cancellation with
independent peers. Decode a typed JSON response and export selected
records as CSV.

Split transport and DNS, HTTP parsing, TLS integration, serialization
and the client. Give UDP its own destination policy if used. Measure
memory under a slow consumer. Use the task runner and client to exercise
typed channels, bounded queues, synchronization, task groups and timers.
TLS for [WebSockets](../examples/websocket/README.md) still needs its
own protocol tests.

## Wave 4. Recover a durable store

Build an embedded key-value store with an in-memory index, a binary
append log, transactions, compaction, concurrent readers and a single
writer. Specify what a successful commit guarantees on each supported
filesystem. Split the work into a binary codec, random-access file I/O,
the index, the transaction protocol and an independent recovery test.
Interrupt writes, flushes, replacement and compaction. Reopen the store
and compare with a reference history. Recover acknowledged durable
commits and exclude partial transactions. Connect the recovery proof to
the same transitions and state which filesystem guarantees it assumes.

## Wave 5. Serve an issue tracker and build the tools

Implement authentication, typed REST routes, SQLite prepared statements
and transactions, configuration, structured logs, metrics and WebSocket
notifications. Use separate packages for storage, HTTP service, live
updates and end-to-end tests. A second client must observe a committed
edit exactly once during a live session. Reject unauthorized edits,
roll back failed writes, restart with saved data and shut down with
slow peers attached. Use explicit clock and randomness grants for time
and session data.

Use the same workspace to exercise a language server, file watching,
machine-readable diagnostics, navigation, completion, generated API
documentation and lint extensions. Move tools such as the formatter,
documentation generator, package manager and selected compiler frontend
tasks into Alunan once they can process real project sources. Run the
old and new implementations against the same corpus before switching.
Add test fixtures, property checks and benchmarks. Evaluate a registry,
publishing and dependency discovery only after defining source identity,
review and offline lock verification. Keep vendored packages usable.

## Wave 6. Measure the compiler and extend verification

Measure parsing, resolution, checking, specialization, native compilation
and linking separately. Compare clean, unchanged and single-edit builds
of the search tool, task runner and WebSocket pair. Require diagnostics
and output to match a clean build after an edit and after deleting the
cache. Use the [MLIR experiment](roadmap.md#evaluate-mlir-on-the-websocket-masking-loop)
to decide whether another backend earns its maintenance cost.

Use the earlier programs to choose missing proof obligations, state
machine exports and Rust bridge contracts. Keep unresolved goals visible
at the source. Check a mutation that changes behavior while preserving
the exit status. Distinguish bounded runs from general proofs. Reopen
verified features when a caller, test or guarantee demonstrates a gap.

## Integrating parallel work

Each workstream starts from an identified commit and uses its own
checkout. Separate changes to shared compiler files into small commits.
The integration owner reconciles command registration, library exports,
provider identities and common indexes. Each lead supplies a base and
tip, changed interfaces, test commands, observed results and unresolved
dependencies. A blocked prerequisite stays open. Do not mark the whole
wave complete until its application passes the release checks.

Start the next independent workstream when its inputs are usable. For
example, task graph work can use fixtures while process pipes are under
development. Track verified changes in the [implementation checklist](implementation.md)
and [current evidence](language-completeness.md#current-implementation).
