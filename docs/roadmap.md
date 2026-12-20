# Alunan implementation roadmap

```alu
fn byteAt(bytes: Bytes, i: IndexBelow(bytes.len())) -> u8 {
    bytes[i]
}
```

Trace a [checked index](../tests/programs/count-bounds.alu) through the
[language rules](reference/types.md) and [native lowering](adr/1308-alunan-mlir.md).
Run `alunan dump-mlir tests/programs/count-bounds.alu` to see the generated operations.

The [original audit](language-completeness.md#original-audit) describes
`f0d94d7`. Its single-threaded verdict predates packages and native
workers. Use [current evidence](language-completeness.md#current-implementation)
for each decision and the [compiler checklist](implementation.md) for
individual language rules. A verified row below covers only its named
test. Partial means a smaller contract works. Missing means the next
test needs implementation. Deferred identifies a prerequisite or a
separate design decision. See [language and tooling proposals](#language-and-tooling-proposals)
for syntax and lint designs that await review. The [delivery plan for
Waves 7 through 11](post-wave-6.md) gives the integration owner parallel
assignments, dependencies and release checks.

## What counts as done

A developer can check, build and run a locked package. Each crate
starts with [core](adr/0070-core-by-default.md).
The [WebSocket client and server](../examples/websocket/README.md)
exercise explicit network and thread grants, independent peers, all
available CPUs, backpressure and shutdown. A proof claim must identify
the checked program, its assumptions and what the author still has to
prove.

Use the [reference tests](#p0-keep-the-reference-programs-working)
and the acceptance cases below to decide when to move on. Reopen a
passing feature for a failing program, a regression or a missing
guarantee in its contract. A new spelling or another input size belongs
in the existing test when it exposes a failure.

| Deliverable | Acceptance for this milestone | Remaining boundary |
| --- | --- | --- |
| Native Rust libraries | Build the locked word counter, JSON, hash collection and regex examples offline. Reject a missing grant or changed reviewed input. | Foreign code can use process authority. |
| Automatic proofs | Generate and audit totality proofs for ordinary functions and loops on native and wasm32. Show source sites and hypotheses for an open goal. | Functional specifications such as [byte occurrence](../verification/Occurrence.lean) need a separate proof. |
| Machine extraction | Compare the actual stream program with its exported steps and both engines. Detect an extra write even when the answer agrees. | The tested inputs and host replies have explicit bounds. |
| WebSocket refinement | Check admission, per-peer storage, frame recipients and retirement against live runs. Reject mutations that preserve the counters. | The general capacity theorem assumes the native atomic and slot rules. Replay covers recorded schedules. |
| Rust verification | Regenerate the checksum bridge proof. Reject arithmetic, length and logging changes. Check both loans on all 256 byte inputs. | The native ABI, pointer provenance and absence of hidden retention remain assumptions. |

[MLIR with LLVM code generation](#compiler-backends) is the primary
pipeline for backend development. Keep the interpreter and C as
references during migration. Run [paired benchmarks](../scripts/mlir/README.md#compare-c-and-mlir)
as each target gains support.

## General-purpose language milestones

The [repository search commands](#search-progress) pass the
[release checks](general-purpose.md#search-release-check) within the
limits below. The [task runner](#task-runner-progress) runs real builds
and skips current outputs. Lean checks which job can start in ten
scheduler cases. The [document client](#document-client-progress)
and [store](#durable-store-progress) have working native commands.
Keep the [reference programs](#p0-keep-the-reference-programs-working)
working as the library grows. Use the [first six waves](general-purpose.md)
to establish real workloads. After Wave 6, freeze speculative language
additions. Continue [independent work in parallel](post-wave-6.md#scheduling-and-handoff)
and close each wave against its combined acceptance tests. Waves 7 through
11 are planned. Self-hosting is out of scope.

| Wave | Deliverable | How to decide when to move on |
| --- | --- | --- |
| 1 | Search the repository. Add generic data types, text and filesystem APIs, Rust imports, tests and formatting. | Compare the search CLI with ripgrep on the same files. Run the new test and formatting commands on real packages. |
| 2 | Run the project's build and verification tasks from a TOML file. | Detect cycles, skip current outputs and keep dependents from starting after failure or cancellation. |
| 3 | Fetch and stream HTTP and HTTPS responses. | Exercise independent peers, explicit trust, redirects, deadlines and cancellation. |
| 4 | Store key-value transactions durably. | Recover after interrupted commits and compaction without exposing a partial transaction. |
| 5 | Run a collaborative [issue tracker](implementation.md#issue-tracker-and-developer-tools). Exercise developer tools on its workspace. | Exercise authenticated HTTP, SQLite and live updates. Use the tools on this repository. |
| 6 | Establish [compiler performance](implementation.md#compiler-measurements) and proof coverage. | Publish clean and incremental measurements, proof limits and the optimized C baseline for [masking](#evaluate-mlir-on-the-websocket-masking-loop). |
| 7 | [Speed up edits and start MLIR lowering](post-wave-6.md#wave-7-make-edits-fast-and-start-the-mlir-comparison). | Reproduce clean and cached results, measure time saved and publish paired C and MLIR benchmarks with each supported workload. |
| 8 | [Simplify the language and improve diagnostics](post-wave-6.md#wave-8-simplify-the-language-and-measure-agent-productivity). | Run exactly ten tasks in Alunan, Rust and Go. Remove redundant rules and measure repair costs again. |
| 9 | [Keep only language primitives in the base](post-wave-6.md#wave-9-keep-the-base-small-and-ship-external-packages). | Audit the base against Rust, migrate extras to external packages and reproduce locked builds offline with explicit grants. |
| 10 | [Specify the language and harden releases](post-wave-6.md#wave-10-define-the-language-and-harden-releases). | Check stable rules against the conformance suite. Reproduce installation, debugging, upgrades and recovery across supported targets. |
| 11 | [Make MLIR the default](post-wave-6.md#wave-11-switch-supported-targets-to-mlir). | Verify each target against C with matched benchmarks, proofs and conformance tests. Demonstrate rollback before switching. |
| 1.0 | [Release the stable subset](post-wave-6.md#alunan-10-release-decision). | Reproduce the release candidate checks on a clean machine. Publish compatibility guarantees and remaining limits. |

### Search progress

[Explicit files and stdin](adr/0330-literal-search.md) pass the
[comparison with ripgrep](../examples/search/README.md#compare-with-ripgrep).
The verifier supplies the basenames and grants each directory separately.
It checked 1,652 files and found 41 matching lines.
[Recursive search](adr/0331-recursive-search.md) visited all 1,673 files
under one root. It matched ripgrep on all 3,877 bytes in path order and
returned 1 with empty output for the absent pattern. Reproduce the
[snapshot comparison](../examples/search/README.md#verify-recursive-search).

[Filtered search](adr/0332-recursive-selection.md) found the ten expected
Alunan lines in six files. [One and two workers](adr/0333-parallel-search.md)
preserve result order under both completion orders. Keep serial search as
the default. Starting a worker group per batch was slower on the snapshot.
The [measurements](adr/0333-parallel-search.md#measurements) include peak
memory and the load on the test machine.

| Available component | What its tests establish | Remaining integration |
| --- | --- | --- |
| [Fields and formatting](adr/0310-search-bytes.md) | Split raw bytes without copying. A short output buffer stays untouched. | The commands stream long lines through the shared renderer. They keep one unfinished line in memory. |
| [Generic records and functions](adr/0300-ordinary-type-parameters.md) | Instantiate `Hit<T>` across modules. Reject a mixed instantiation, an illegal copy and an invalid unused helper. | [Typed sequences](adr/0380-typed-sequences.md) preserve earlier matches on failed growth. Elements must be Copy records without owners or loans. |
| [Recursive walk](adr/0320-recursive-directory-walk.md) | Visit one path at a time and close outstanding cursors on cancellation. Listing grants no file reads. | Both commands retain sorted paths. Excluded directories still cost a listing. |
| [Package tests](adr/0340-package-tests.md) and [formatting](adr/0350-source-formatting.md) | Discover direct test files for both commands. Check required proofs before running filtered assertions. | Both commands pass on the combined search package. |
| [Rust byte patterns](adr/0360-rust-byte-patterns.md) | Distinguish invalid syntax, offset zero and a miss. Release the compiled pattern after the search. | [Regex search](adr/0361-streaming-regex-search.md) reads stdin and explicit files. Literal binaries have no Rust dependency. The selected matcher omits Unicode property tables. |
| [Search output](adr/0370-search-output.md) | JSON Lines preserves arbitrary bytes. Both JSON and color stream a 2 MiB line through a slow pipe. | All three literal commands share the renderer. A blocked pipe can delay shutdown. |
| [Path filters](adr/0371-search-filters.md) | The standalone caller agrees with ripgrep on nine globs and nested ignore files. | Both directory commands skip excluded reads. Git ignore settings are outside this subset. |

### Task runner progress

The [`tasks` command](../examples/tasks/src/main.alu) uses the
[indexed planner](adr/0415-task-index.md). For the
[package manifest](../examples/task-config/tasks.toml) it prints `check`,
`format`, `lint` and `test` in that order. A cycle leaves stdout empty.
The [scheduler](../examples/task-graph/src/schedule.alu) returns
[`Launch.Start(index)`](adr/0403-payload-enum-results.md), `Wait` or
`Done`. Only `Start` gives the runner a task index.

On a reverse chain of 128 tasks, the indexed preview calls the
[decoder](adr/0400-task-manifests.md) once per declaration. The
[callback planner](adr/0404-task-planning.md) made 25,271,101 calls
for identical output. These measurements cover planning only.
A [generic fold](adr/0301-copy-record-slices.md) over the planner's edge
and range types checks the same loop with two record types and three callbacks.

The preview assumes each command succeeds. The runners use the
[dependency graph](adr/0401-task-graph.md) to track actual results.
The [serial runner](adr/0411-task-execution.md)
[prepares every request](adr/0407-task-command.md) before launching
[granted tools](adr/0402-granted-tools.md). When the format check fails,
lint still runs and the runner skips the dependent tests.
The [exit status conversion](adr/0414-checked-int-conversion.md) preserves
all 256 child codes with one explicit range check.
[Paired launches](adr/0406-tool-pair.md) require `ALUNAN_PARALLEL_TOOLS=1`
and check both requests before starting either job. The supervisor drains
four pipes and returns both results in request order.
The [parallel runner](adr/0412-parallel-tasks.md) starts `check` and
`format` together. It waits for both before starting `lint`. Only a
successful set of prerequisites allows `test` to start.

[Task keys](adr/0405-task-keys.md) distinguish
a change to `check`, which also affects `test`, from an edit to a comment.
[File observations](adr/0409-task-inputs.md) hash declared inputs and
the executable. [Success records](adr/0410-task-cache.md) store the key
and output digest. The [cached runner](adr/0413-incremental-tasks.md)
invalidates a previous success before launch. It checks outputs again
after a successful command. Run the [three-task example](../examples/tasks/CACHED.md)
twice. The second run starts no tools. Changing the generator starts
`generate` and `bundle`, leaving `docs` untouched.

[Cancellation and completion](adr/0408-task-machine.md) agree on 237
cases across Lean, the interpreter and native code. These checks cover
the final task bytes. Ten [job selection cases](adr/0416-task-eligibility.md)
include the caller's dependency lookup. Lean rejects a change that lets
a dependent task start after its prerequisite fails. These cases cover
up to three tasks and stop before launching a process.
The [implementation checklist](implementation.md#task-runner) tracks actual
launches, filesystem observations and reuse of earlier results.

### Document client progress

The [HTTP response decoder](adr/0500-http-response-framing.md) accepts
one-byte reads and keeps the unused suffix for a pipelined response.
The [fetch command](../examples/fetch/README.md) checks the
[requested name and port](adr/0502-tcp-authority.md) before DNS lookup.
The resolved address needs a separate connection grant. [GET](adr/0501-fetch.md)
streams bytes as they arrive. The [issue exporter](adr/0510-document-records.md)
waits for complete framing and valid JSON before writing CSV. Only
[`Step.Record(issue)`](adr/0511-record-payloads.md) carries a row.
`Step.End` confirms the end of the array.

Local peers on macOS and Linux verified deadlines, cancellation and
backpressure. A direct fetch rejects redirects. With
[`--follow`](adr/0503-fetch-redirects.md), each new destination must
match the original name and port. The client stops after five redirects.
The [upload command](adr/0504-streaming-put.md) streams a chunked PUT
from stdin and requires a final 204 and successful close. It never
retries or follows a redirect. [`batch`](adr/0505-batch.md) sends two to
eight GET or HEAD requests on one connection. It checks every path
before connecting and keeps replies in request order.

The [TLS probe](adr/0520-rust-tls-client.md) stops before compilation.
Both rustls 0.23.46 and ring 0.17.14 require build scripts that the Rust
bridge rejects. HTTPS remains open until an admitted implementation
verifies the requested name and issuer against an explicit trust root
before the first HTTP write.

A [standalone TLS experiment](adr/0521-native-tls-records.md) sent
zero HTTP bytes on five certificate failures. It used a C client
and a Go peer. The [static build](adr/0522-static-tls-provider.md)
stopped before sending a request when initial seeding or reseeding
failed. On arm64 macOS the [memory-only build](adr/0523-tls-client-inputs.md)
reduced the linked imports from 81 to 71 by removing directory and
environment access. It still calls `CCRandomGenerateBytes`. The existing
entropy grant covers `getentropy`. The [standalone check](adr/0524-tls-admission.md)
pins the build inputs and checks the four client entry points and 71 imports.
It runs outside the compiler. `fetch` still has no HTTPS support.

### Durable store progress

The [binary log](adr/0600-store-log.md) groups puts and deletes into
transactions. Both engines replayed the same operations as the Python
reference at all 81 byte cuts of a three-transaction history.
This comparison runs in memory. On a managed file,
[`readAt`](adr/0610-positioned-file-reads.md) lets a lookup read a value
without changing where a sequential scan resumes. The
[ordered index](adr/0630-store-index.md) checks a whole transaction
before applying any of its puts or deletes. It can
[replace an offset](adr/0381-sequence-assignment.md) in a full sequence
without allocating. Insertion checks that growth succeeded before
shifting any entries.

The [store commands](../examples/store/README.md) refuse to append
after a torn or corrupt transaction. A [commit](adr/0620-store-commit.md)
acknowledges one frame after file sync and close. A writer killed before
acknowledgement can leave a complete frame. Reopen the log before
retrying. [Lean checks](adr/0640-store-recovery.md) that every accepted
trace retains the acknowledged prefix. Both engines matched on 82 logs.
A changed decoder turned deletes into empty puts and left every frame
boundary unchanged. The operation check caught it.

During [replacement](adr/0650-store-publication.md), two readers kept
the original 5,187 bytes through the rename. A fresh reader saw the
5,144-byte replacement. The [compactor](adr/0660-store-compaction.md)
writes one frame per live key, rebuilds the proposed index and checks
every key and value before publishing. This can grow a densely packed
log. A single writer must retain exclusive access through publication
and reconciliation. The [query command](adr/0670-store-query.md)
holds one file open from the first scan through the final positioned
read. In the rename test, it read the old value at offset 71. A fresh
query read the replacement at offset 65,561.
The [store checklist](implementation.md#durable-store)
keeps the proof of the decoder for arbitrary inputs open.

### Issue tracker and developer tools

The [HTTP fixture](adr/0730-issue-http.md) rejects duplicate fields
and handles a second request while another connection stalls. Its
replies use fixture data. Connection callbacks cannot launch tools.
The [route decoder](adr/0720-issue-routes.md) requires a quoted
`If-Match` version on edits. The [JSON writer](../examples/issue-api/src/json.alu)
uses the committed version and event ID.
The [storage package](../examples/issue-storage/README.md) runs an
explicitly granted Python adapter in a private directory. [SQLite](adr/0710-issue-storage.md)
commits the edit and event together. Two writers that present the same
version cannot both succeed. An interrupted reply can leave an edit
committed, so read back the issue before retrying.

The [service handler](adr/0731-issue-service.md) takes a role from its
caller. Denied requests and read-only edits leave the adapter idle.
The handler returns the winning edit's event bytes.
[Temporary reader and editor sessions](adr/0732-issue-sessions.md) expire
after five minutes. The [loopback tracker](adr/0733-issue-tracker.md)
checks these sessions before calling storage. In a race between two
edits with the same version, one returned 200 and one returned 412.
The [WebSocket subscriber](adr/0734-issue-live.md) received one message
matching the successful reply and the saved event. The tracker checks
the session again before each send. A disconnected reader must fetch
the current issue over HTTP. The server keeps no replay queue.
[Local counters](adr/0735-issue-telemetry.md) distinguish an edit from
each completed send. The 64 most recent records contain only event names.

[`alunan check --json`](adr/0700-check-diagnostics.md) reports byte ranges
in saved files. In the search package, replacing `args.index` with
`badToken` marks exactly those eight bytes. Repairing the file clears
the report. [Vim](adr/0701-saved-diagnostics.md) shows the error on the
saved file, even after multibyte text, and clears marks on edits.
[Definition lookup and import completion](adr/0702-saved-navigation.md)
use the checked package. In Vim, `:AlunanDefinition` follows an imported
function through a re-export. `:AlunanImport` completes public names.
Set [`g:alunan_watch`](adr/0703-saved-dependencies.md) to the saved
dependencies that should trigger another check. The default list is empty.
Use [`alunan doc std::fs`](adr/0704-api-docs.md) to find file operations
offline. In `examples/issue-api`, `alunan doc --locked issue_api::decode`
shows the public signature after checking the package. A
[reviewed project lint](adr/0705-issue-lint.md) catches a discarded
header write in a copy of the tracker. The rule also flags unrelated
discarded results because the lint record omits the callee’s name.
The [tracker checklist](implementation.md#issue-tracker-and-developer-tools)
covers the service, database, notifications and editor integration.

### Compiler measurements

[Two runs of the four application builds](adr/0800-application-build-phases.md)
found different costs for clean and warm builds. Checking took 74% to
95% of clean build time. With unchanged files, compilation and linking
still ran. The native driver used 88% to 95% of the elapsed time.

[Executable reuse](adr/0901-unchanged-native-builds.md) cut the median
unchanged WebSocket server build from 668 ms to 176 ms in five pairs
on a busy arm64 Mac. The compiler still checks the program, required
proofs and linked imports. Reading and hashing the toolchain accounts
for much of the remaining cost. The [50 ms target](post-wave-6.md#build-measurements)
remains open.

[Tracing the cold check](adr/0902-websocket-checking.md) found three
arithmetic proofs that retried with target bounds. Skipping two initial
queries saved 0.74% of solver work but rejected a guarded read in grep.
The compiler still tries the symbolic proof first.

Putting the [nonempty group checks](adr/0903-uri-cost.md) beside the
IPv6 slices reduced solver work for the whole server from 10,508,952
to 9,533,438 units. Both parsers accepted the same 602 hosts out of
11,639. The 500 ms cold check target remains open.

### Compiler backends

Use the [Alunan MLIR pipeline](adr/1308-alunan-mlir.md) for new backend
work on arm64 macOS and the Thumb weather board. Run
`alunan build --backend mlir` to lower checked functions through the LLVM
dialect to native objects. The [direct LLVM emitter](adr/1307-llvm-objects.md)
shares the runtime and skips MLIR. MLIR is the default for these targets.
C provides an independent comparison. Explicit MLIR builds fail if the target or tools are unavailable.

The [example comparison](../scripts/mlir/examples.py) covered 75 macOS
programs, four Thumb images and one required rejection. It compares build
outcomes. For execution results, see the [paired runs](../scripts/mlir/dialect-arm64-macos.json).

### Earlier standalone experiments

[Scalar MLIR lowering](adr/1300-checked-scalar-mlir.md) handled
calls and branches in seven standalone cases, including the task
runner’s status guard. Both MLIR readers require a single checked
64-bit arm64 macOS graph. The interpreter, optimized C and MLIR agree.
The optimizer folded every case to a constant. These process timings
cannot establish how fast a live task runner would run.

The [paired driver](../scripts/mlir/README.md) rebuilds the mask and
scalar cases together. It checks that both mask programs selected the
same loop and that the reports used the same compiler and revision.

The [argument count comparison](adr/1301-runtime-arguments.md) keeps the
branch in both optimized objects. All three engines agree at 255 and
256 arguments, counting the program name. Changing the guard exposed a
wrong result that the process exit code alone concealed.

The [argument reader](adr/1303-argument-bytes.md) also checks for a
missing argument, an empty argument and a leading `!`. The [indexed
scan](adr/1304-indexed-scan.md) checks the loop bound before each load
and returns the offset of the first `=`. A [borrowed byte range](adr/1305-borrowed-slices.md)
carries its own length through calls, so a delimiter in the next entry
cannot change the result. Adding [variable endpoints](adr/1306-dynamic-slices.md)
expanded the comparison to 74 inputs across the interpreter, optimized C
and MLIR on arm64 macOS.

The [mask correspondence proof](adr/1302-mask-correspondence.md) checks
the order and value of byte stores for any length, including a split
with a rotated key. Lean and a compiled reference caught the same lane
change. The instruction mapping, machine arithmetic and LLVM remain
trusted.

### Language comparison

The [benchmark kit](../scripts/ergonomics/README.md) fixes
[ten tasks](adr/1000-agent-tasks.md) for Alunan, Rust and Go. Each
attempt gets its own project. A private runner rebuilds the submission
and checks its behavior. The controls test the runner. Only fresh
agent attempts count toward the comparison.

In the [first 30 attempts](adr/1003-agent-baseline.md), 28 submissions
passed. The Alunan broadcast server exited before listening. The Go
scheduler reset a connection on failure, a case where the prompt left
shutdown behavior unspecified. Nine Alunan attempts hit an import
diagnostic first. Each task had one attempt per language.

The [caller audit](research/language-audit.md) found 91 enum declarations
and 206 matches. They now use [one comma rule](adr/1001-language-audit.md)
without source changes. A rejected `&state` in the scheduler now points
to the full slice that `ready` expects. When a write invalidates a saved
slice, [the diagnostic](adr/1002-loan-origins.md) also points back to the
`state` parameter in `claim`.

### Library boundaries

The [library inventory](research/library-inventory.md) records 250 public
declaration paths. [Wave 9](adr/1100-library-inventory.md) proposes
moving 151 into explicit packages. The [Base64 package](adr/1101-base64-package.md)
builds outside the checkout. Its caller needs no allocator or host
services. WebSocket upgrades and temporary issue sessions now import
it through their manifests. Removing the old export left 249 public
paths under the same three roots, with 59 implicit names.
The [Cargo test](research/library-inventory.md#review-changes-to-compiler-exports)
checks registered exports against the reviewed bindings.

The [ordered byte collection](adr/1102-ordered-bytes.md) handles insertion,
deletion and lookup. Store replay decides which transactions to apply.
Search and store replay now import [whole-file reads](adr/1103-file-reader-package.md)
through their own package locks. The caller still supplies a read grant and
allocator. Removing `std::fs::readFile` reduced the total to 248 public
paths. The number of implicit names stayed at 59.

A [private index](adr/1104-local-package-index.md) restores two versions
of Base64 and the session library from a reviewed lock and receipt.
The relocated caller runs offline after the index is removed. Publisher
authentication remains open.

The [byte field package](adr/1105-byte-fields.md) splits and trims borrowed
bytes. A relocated caller matched 72 Python cases in both engines.
Eight packages now depend on it directly. The migration removed five
built-in names, leaving [243 public paths](research/library-inventory.md#byte-fields).
Search filters use the same delimiter scan as the line reader.

The [handshake digest package](adr/1107-handshake-digest.md) checks
the 20-byte result against raw test vectors, including lengths on both
sides of the padding boundary. The WebSocket and Base64 callers use it
through their locks. Retiring `core::encoding` leaves [242 public paths
and 26 child modules](research/library-inventory.md#handshake-digest).

In [five arm64 macOS comparisons](adr/1106-package-footprint.md),
adding an unused Base64 dependency left the 33,432-byte executable
byte-for-byte identical. Calling the encoder added 260 bytes of code,
including the caller. Two versions of a separate client ran offline
after the test removed its compiler, sources and package index.

### Language reference and conformance

[Version 1 of the reference](reference/README.md) covers integer arithmetic,
checked conversions and short-circuit evaluation. [ADR 1200](adr/1200-language-reference.md)
connects each rule to [executable cases](../tests/conformance/README.md).
The runner accepts `toInt(256)` as a conversion but returns 2 for an
invalid process status. Both engines must also agree on the output
when a branch changes without changing the exit status.

The [ownership chapter](reference/ownership.md) follows moves and loans
through store replay. The [native cleanup probe](adr/1201-ownership-conformance.md)
detects reversed releases even when status and output remain identical.
The [worker probe](adr/1204-worker-conformance.md) checks the bytes the
parent sees after join. A changed worker still returned 17 but wrote
`X|XB|XCC|` in place of `A|BB|CCC|`.

The [error chapter](reference/errors.md) follows `?` through a CSV preview.
With six bytes of storage, the preview rejects row 2. With seven, it
prints row 2 and rejects row 3. The [checks](adr/1205-error-conformance.md)
compare both streams because each failure returns 1.

The [grammar chapter](reference/grammar.md) explains when grouping
changes which calls run. The [checks](adr/1206-grammar-conformance.md)
compare the printed values and check that the formatter rejects all
23 malformed edits without changing their bytes.

The [type chapter](reference/types.md) follows the issue writer’s
event ID. Passing `0` directly supplies a `u64`. An unannotated
local initialized with `0` has type `usize`. The [caller tests](adr/1207-type-conformance.md)
check both spellings and the diagnostic on the second call.

The [effect cases](adr/1202-effect-conformance.md) distinguish a missing
append grant from a granted directory with no log by checking how much
input the command reads. The [module cases](adr/1203-module-conformance.md)
check which names a client can import. Changing the Base64 padding in a
local dependency changes the bytes the client returns under the same lock.

## Implementation order

Keep P0 green throughout. The following five priorities link each
claim to its source, tests and counterexamples.

1. **Verified for the native profile.** [Rust std](adr/0179-native-rust-std.md)
   runs the word counter and [JSON log parser](../examples/rust-json/README.md)
   on all three native targets. The latter rebuilds offline with a
   locked third-party crate. Run
   `sh tests/rust-std.sh` and `cargo test --locked --test packages rust::`.
   Reject a shared unit under any narrower edge and a missing root grant.
   The [default Rust hash map](../examples/rust-hashmap/README.md) needs
   a separate [entropy grant](adr/0232-rust-native-entropy.md). Remove
   the grant and require rejection even when the host already imports
   `getrandom` and `poll`. The direct grant covers one crate without
   Cargo dependencies. The [JSON key checker](../examples/rust-json-keys/README.md)
   uses a separate [graph grant](adr/0251-rust-entropy-graph.md).
   Enable `std` on `hifijson` without changing `Cargo.lock` and require
   rejection. The grant pins the selection, features and edges.
   A separate [source digest](adr/0258-rust-entropy-sources.md) covers
   local library manifests, modules and included data. Change
   `duplicates += 1` to `duplicates += 2` and preserve the timestamp.
   Locked check, build and run must reject the edit. Moving the checkout
   or adding an unused file must still work. The [regex example](../examples/rust-regex/README.md)
   matches byte logs with only the crate's `std` feature. Enable
   `perf-backtrack` to invalidate the graph grant. Change `ERROR` to
   `DEBUG` to invalidate the source digest. Both edits leave the lock
   unchanged. [Compile-time environment checks](adr/0267-rust-entropy-environment.md)
   reject `env!("CARGO_MANIFEST_DIR")` in a local library under a graph
   grant. Test a move with the same lock and sources. Require check,
   build and run to name the rejected variable without printing its
   value. The review assumes stable files during compilation and
   cannot restrict how foreign code uses the process.
2. **Partial.** [Automatic totality](adr/0180-automatic-totality.md)
   handles acyclic graphs and [counting loops](adr/0184-counted-loops.md).
   Run `python3 -Bu tests/obligations.py` for changed guards, byte reads,
   helper calls, a missing increment and a read at the end of a slice.
   The compiler proves scalar bounds in `parity` and an early return in
   `containsZero`. [Nested induction](adr/0188-nested-induction.md)
   handles three dependent counters. [Consecutive loops](adr/0190-consecutive-loops.md)
   can reuse a counter. [Loop proofs through calls](adr/0192-loop-callers.md)
   cover both returns in `noZero`. [Repeated calls](adr/0195-repeated-loop-calls.md)
   cover `twoCounts` and `countThenReach`. [Conditional calls](adr/0199-conditional-loop-calls.md)
   cover both arms in `branchAfterCall` and `chooseSearch`. [Descending
   loops](adr/0200-descending-loops.md) cover a reverse search after a
   decrement. [Distance to a target](adr/0201-distance-to-target.md)
   proves progress on both sides of the target in `seek`. A [decreasing
   sum](adr/0208-counter-sums.md) proves termination for `reducePair`
   even when one counter increases. [Counter resets](adr/0210-lexicographic-descent.md)
   cover `resetPair` when the sum increases. The generator tries one
   order. The [nested byte search](adr/0215-byte-search-totality.md)
   in `matches` terminates for arbitrary valid inputs with either
   `i < n` or `n > i`. [Entry guards](adr/0233-entry-guards.md)
   cover a separate return for an empty pattern. [Branching updates](adr/0243-inner-update-branches.md)
   prove that `matchesPairs` can advance by one or two bytes and still
   terminate. A [break](adr/0252-nested-search-break.md) now carries
   the inner guard into the full-match test. Redirect it to the inner
   loop without advancing and require Lean to reject the proof.
   Check the [occurrence specification](../verification/Occurrence.lean)
   separately. The `break` variant terminates but misses a one-byte
   exact match. In a [shared decision](adr/0264-shared-search-decisions.md)
   both incoming arms must prove the index bounds. Three consecutive
   joins each reuse one lemma. Add a loop before the break and check
   that the open goal shows four guard spans and both inputs’ bounds.
   [Mutable word receivers](adr/0269-usize-receiver-totality.md) include
   the finite cursor's `Counter.next`. Run `python3 -Bu tests/cursor-obligations.py`.
   Reverse the zero guard and require failure at zero. Check the
   32-bit proof against the 64-bit graph and require a width error.
   The [finite scan](adr/0271-finite-cursor-scan.md) returns within
   190 steps for every valid initial count. Each `Some` restores a
   smaller count. Reject a stale count, a repeated byte without
   progress and a double move. [Cursor induction](adr/0273-cursor-induction.md)
   proves the variant that removes the upper guard and tests for zero
   after the decrement. Reverse the exhaustion edge and require a
   failure. [Guarded induction](adr/0278-guarded-cursor-induction.md)
   covers a cutoff of seven or one billion. Reject a subtraction of two
   when only one byte remains. [Both byte returns](adr/0281-cursor-byte-paths.md)
   preserve progress with `left != 3` or a reversed comparison. Check
   that each path reads only its own initialized slots. With three
   return paths and no upper guard, require the open goal to show the
   input bound and both call sites.
3. **Partial.** [Machine extraction](adr/0100_formal_verification/0104-machines.md)
   records [each step](adr/0181-machine-paths.md) of exported functions.
   Run `python3 -Bu tests/lean.py` for correspondence and both origins
   of a duplicated write. [Selectors](adr/0185-operation-selectors.md)
   cover both installed handlers. Run `cargo test --locked stream_reports_match`
   for all 20 split points in both native commands. [Local arrays](adr/0191-local-byte-arrays.md)
   cover byte writes and read-only slices, including the server's `trim`.
   [Whole-array loans](adr/0196-mutable-call-loans.md) preserve writes
   through nested calls and errors. [Mutable slices](adr/0197-mutable-ranges.md)
   preserve adjacent writes and untouched bytes. [Read handlers](adr/0198-mutable-handler-input.md)
   expose a stray store even when both the count and events agree.
   [Read counts](adr/0202-read-count.md) must fit the borrowed slice.
   [Handler captures](adr/0206-handler-captures.md) preserve a partial
   line across reads. At all six cuts of a five-byte input the handler
   flushes the suffix only at EOF. [Buffer growth](adr/0218-stream-buffer-growth.md)
   in [stream](../examples/stream.alu) now agrees across Lean, the
   interpreter and native code at five read boundaries and two allocation
   failures. A cancelled read causes no write. A broken pipe at EOF
   causes one write attempt. Both paths release the buffer once.
   The [partial write test](adr/0234-partial-writes.md) checks
   that `writeAll` offers `cd` after two bytes of `abcd` succeed. Test
   zero, error, success and an oversized count. Only Lean and C see the
   raw invalid count. [Suspended writes](adr/0240-write-all-when-ready.md)
   compare `writeAllWhenReady` with native task switches. After two
   short writes of `abcdef`, the task offers `def` on readiness and
   confirms three bytes on cancellation. A busy retry returns the
   right result but skips both waits. [Two parked writers](adr/0250-two-suspended-writers.md)
   resume with `cdef` and `def` in either order. Shutdown preserves
   counts of two and three. If one writer finishes before shutdown,
   the other keeps its own count and makes no further write. Both
   schedules recover both admission slots. Lean checks the individual
   traces. The native probe checks wake order and cleanup with scripted
   writes. Delivery to stdout and eventual readiness remain open.
   The [finite cursor](adr/0260-fallible-cursor-machine.md) returns
   `Some(255)`, `Some(0)` and `None` from a starting count of two.
   All three engines agree on the result and final count for inputs
   0 through 3. Reject a copied option and a decrement that preserves
   the error. The [I/O reader](adr/0265-reader-eof.md) makes one read
   for two pulls at EOF. Move the guard below the read. Both replies
   and the final flag stay the same, but all three engines detect a
   second read. Six scripts drive the [full scan](adr/0270-scan-cleanup.md)
   through cancellation, EOF, a bounds error, two refused allocations
   and a broken pipe. Check the signed status and the order of reads,
   releases and line requests. Moving a release or changing `body` to
   `BODY` must fail the trace check even when the status agrees.
   The [lending scan](adr/0272-lending-cursor.md) yields `ab` and `bc`
   from `abc` and stops at offset two. Returning `ab` instead of `bd`
   on `abd` must fail the view check despite unchanged offsets and
   answers. [`nextOrReset`](adr/0276-lending-cursor-reborrow.md)
   restores the cursor twice, first to the helper and then to its caller.
   Changing the exhaustion reset to one must fail even though all three
   replies agree. Reject a second pull while the view remains live.
   The [original caller](adr/0280-lending-cursor-caller.md) exports
   with its `&[Bytes]` argument. Changing the slice from `b` to `a`
   changes the status from zero to six. Pulling again before the read
   fails the loan check. The empty `pause` returns immediately. The
   [full-pipe test](../tests/library/task-output.py) covers native suspension.
4. **Partial.** [WebSocket refinement](adr/0100_formal_verification/0105-refinement.md)
   connects [interleavings](adr/0100_formal_verification/0108-concurrency.md)
   to [two native tasks](adr/0182-native-dispatch.md). Run
   `python3 -Bu tests/dispatch.py` for shared storage and wrong echo
   mutations. [Slot reuse](adr/0186-slot-reuse.md) checks two live
   sessions across three admissions. The two-worker run pauses both
   tasks in the same local slot. [Admission accounting](adr/0193-admission-accounting.md)
   checks capacity after a failed accept. Force both workers to load
   the same count and reject a retry that skips the updated value.
   [Worker traces](adr/0203-worker-traces.md) tie each observed frame
   to a live slot. Omitting a failed reservation and its rollback must
   fail even when the counters balance. The [optimized
   operations](adr/0207-admission-atomics.md) must use sequential
   consistency at six sites. The proof trusts the probes and the IR
   extractor. [Capacity conservation](adr/0212-capacity-conservation.md)
   holds after every step in any finite interleaving of the modeled
   workers. [Live storage](adr/0214-live-dispatch-storage.md) must stay
   disjoint as peers join and leave. Run `python3 -Bu tests/dispatch_storage.py`
   for three peers, one replacement and a reply sent to the wrong peer.
   [Compiled return paths](adr/0222-admission-returns.md) check rollback
   and retirement. Skipping one rollback leaves six replies unchanged
   but loses capacity. Slot ownership and context switches remain
   assumptions. [Consecutive messages](adr/0235-consecutive-fragment-sequences.md)
   now cover binary `abc`, then text `new`, on a single admission.
   Reject a stale echo or wrong recipient with unchanged counters.
   [Split UTF-8](adr/0245-split-utf8-dispatch.md) checks offsets 1 and 5
   while a second peer finishes its binary message. Invalid continuation
   and truncated final text both produce close code 1007. The test
   rejects a lost offset even when all replies match. It covers one
   native schedule with up to four bytes per fragment.
   [Two workers](adr/0253-split-utf8-slot-reuse.md) keep offsets 1 and 2
   in slots with the same local number. After the first peer closes,
   its replacement starts at zero and receives `new🌍!`. The other peer
   receives `bc€!`. Under the [production listener condition](adr/0262-replacement-listener.md)
   both workers reserve capacity. Run each worker first and require the
   other to roll back. The replacement can reuse the retired slot or
   take a second slot beside the live peer. [Before the first frame](adr/0266-replacement-first-frame.md),
   any finite sequence of other peers' actions can run in the replay.
   The [same applies before admission](adr/0268-replacement-lifetime.md).
   In both native runs the live peer completes `€` before admission
   and appends `!` before the replacement reads. Reject a replay that
   loses either advance, from 2 to 5 or from 5 to 6. The proof covers
   accepted histories. The probes cannot observe transient writes.
   [Extended lengths](adr/0274-extended-dispatch-lengths.md) cover a
   125-byte ping during slot reuse. Reject a change to byte 124 after
   the pong. Check that the echo of a 126-byte message uses the length
   of the whole message even when the last fragment is empty.
   [Two live peers](adr/0274-extended-dispatch-lengths.md#two-byte-and-eight-byte-lengths)
   receive 65,535 and 65,536 bytes on one worker. Lean runs `Storage.accepts`
   on the captures. Reject an echo that advertises 65,537 bytes even
   when every payload byte reaches the right peer. Repairing the length
   alone must restore acceptance.
5. **Verified under the stated loan premise.** [Checksum composition](adr/0183-rust-checksum-proof.md)
   uses Charon and Aeneas on the generated entry. Run the
   [proof test](../examples/rust-checksum/README.md#check-the-proof).
   [Window selection](adr/0194-checksum-window.md) covers the caller's
   guards and byte range. Change arithmetic, length, logging, the Alunan
   argument and the start of the slice separately. [Storage reuse](adr/0204-checksum-reuse.md)
   checks both byte orders even when the checksum stays the same.
   [Ordered calls](adr/0211-checksum-answers.md) check different answers
   from the same entry after a byte changes. The [native caller](adr/0220-native-checksum-caller.md)
   check covers `incrementSum(255u8)` on arm64 macOS. A separate
   [compiled probe](adr/0236-checksum-byte-arguments.md) takes every
   byte argument. Five mutations still return true for all 256 inputs.
   Lean must reject each. The [loan check](adr/0263-checksum-pointer-uses.md)
   follows the pointer into the slice and the slice through the adapter
   to the byte reads. Reject forwarding to an empty helper, an address
   cast, a redirected call and pointer recovery before translation.
   The [linked probe](adr/0275-linked-checksum-loans.md) checks the
   address against the caller's slot at entry and return for all 512
   calls. Redirect the second call to a copy. Every sum stays correct
   and every second address must fail the check. The probe observes an
   instrumented build. Native provenance, storage lifetime and absence
   of hidden retention remain assumptions.

## P0. Keep the reference programs working

| Status | Contract and source | Acceptance test |
| --- | --- | --- |
| Verified | The [checker](../src/adr_0061_constraint_checking.rs) [bounds solver work](adr/0177-proof-work.md) per function and bounds symbolic words for [unsigned products](adr/0166-unsigned-products.md). | In `examples/websocket`, run `HOME=$(mktemp -d) ../../target/debug/alunan check --trace --locked`. Compare solver counts for all four copies of the decimal and IPv6 loops. Reject an overflowing product on wasm32. |
| Verified | Both [upgrade roles](../examples/websocket/src/handshake.alu) use [bounded line reads](adr/0172-delimited-reads.md) and stop at 16,384 field bytes including the blank line. | In [verify.py](../examples/websocket/verify.py), accept an exact fit followed by a frame. Keep the socket open. Require rejection with one byte left after a field and with an incomplete field at the limit. Compare native and replay with `python3 -Bu tests/finite.py`. |
| Verified | [Typed frames](../examples/websocket/src/frames.alu), plain TCP echo, fragmentation, ping, close and cancellation. The client sends one message. Both roles cap messages at 1 MiB. | Run `sh examples/websocket/verify-all.sh`. Require independent peers in both directions, a 32 MiB slow reader alongside a responsive peer, no second close after partial output, descriptor recovery and port reuse. |
| Verified | [Joined workers](../src/adr_0071_host_environments/native.c) and [connection scheduling](../src/adr_0071_host_environments/network.c) use all available CPUs with an explicit thread grant. Admission allows up to 32 tasks per worker within the descriptor budget. | The same script counts workers plus the launcher on macOS and Linux, repeats with one CPU and a sparse pair, fills the slots and releases one. The [relay](../examples/websocket-relay/verify.py) must still open upstream sockets under descriptor pressure. The worker fixture pauses one echo per worker until all have entered. It gives no throughput guarantee. |

## P1. Keep the compiler and host contracts consistent

| Status | Contract and source | Acceptance test or next change |
| --- | --- | --- |
| Verified | [Modules](../src/adr_0067_modules.rs) and [packages](../src/adr_0068_packages.rs) support visibility, re-exports, local dependencies, workspace selection and a path lock. Edits to ordinary path dependencies stay live. | `cargo test --locked --test packages` must reject private construction, cycles, ambiguous membership and stale locks. Build the [relay package](../examples/websocket-relay/alunan.toml) against the WebSocket library. |
| Verified | [Build](../src/adr_0058_tooling_defaults.rs) checks one target per invocation. It stages the selected binaries and protects source and proof inputs. Each rename commits separately. | Run the package suite, `python3 tests/native-imports.py` and `python3 tests/verification.py`. Fail the second binary's link check and preserve both old executables. Reject output aliases of required inputs. |
| Verified | [Suspension marks](adr/0284-suspension-sites.md) use compiler spans in a saved standalone file. | Run [the headless Vim test](adr/0284-suspension-sites.md#checks). Underline `apply(wait)`, leave `apply(quiet)` clear and remove the mark after an edit. `cargo test --locked --test suspension` also checks rejection without an editor. |
| Verified | [Checked path assembly](adr/0286-assembled-paths.md) lets the [writer](../tests/programs/assembled-path.alu) build `api/today.log` in caller storage. | Run `cargo test --locked assembled_path`. Require two component checks and zero scans of the completed name. A 16-byte name reaches the host. A 17-byte name fails before opening. Reject an unchecked stem, a changed suffix and a missing grant. |
| Partial | The [arm64 macOS distribution](adr/0040-compiler-distribution.md) includes the compiler, the Vim script and committed examples. | Run `scripts/build-macos.sh` and `python3 -B tests/package-macos.py`. Compare extracted grep with system grep in both engines. Run the [remaining installation checks](implementation.md) on a second Mac without developer tools. |
| Verified | [Core exports](../src/adr_0070_core_by_default.rs) need no host by default. [Bindings](../src/adr_0071_host_environments/bindings.rs) select explicit services. Native code covers the [twelve initial requests](host/contracts.md#operation-list), TCP and workers. | Check missing grants before entry, partial I/O, failed sync and consuming close in [provider fixtures](../tests/library). Run `python3 tests/wasi.py` for exact imports on both WASI versions. |
| Verified | [Standard library](../src/library) covers byte slices, UTF-8, unsigned decimal formatting, URI, codecs, bounded streams, file copy, clocks and entropy. [WriteError.Closed](../src/adr_0009_recoverable_errors.rs) distinguishes an unavailable descriptor from a broken pipe. | Distinguish a [closed stream](adr/0170-inherited-streams.md) from a broken pipe in [the inherited stream test](../tests/library/inherited.alu). Preserve confirmed counts on a short write followed by failure. Keep the catchall for unknown errors. |
| Partial | [Ownership](ownership-correctness.md) covers selected views, cleanup and swaps. The [finite model](../src/adr_0014_explicit_cleanup/model.rs) covers two allocations and two independent shared views. | Run `cargo test --locked ownership_model` for [failed growth and swaps](../tests/programs/arena-swap.alu). The compiler and model agree on 54 single-block and 200 two-block view programs. The [loop](../tests/programs/swap-loop.alu) checks fresh views across swaps and release order on exit. [Failed growth](../tests/programs/arena-join.alu) preserves a view across a join and releases both owners to the right arenas. The [physical model](ownership-correctness.md#when-can-growth-release-the-original-allocation) checks a third live allocation, copy before release and both cleanup orders. Run `cargo test --locked --test native_grep arena`. [Two growth attempts](ownership-correctness.md#can-a-new-request-reuse-the-first-address) cover four allocation outcomes and two release orders. Run `cargo test --locked ownership_model_growth` to check a reused address with a fresh request identity. The [machine proof](adr/0289-buffer-histories.md) covers arbitrary finite histories on one buffer. Run `python3 -Bu tests/buffer_history.py`. Omitting either release must break the proof. Physical address reuse still has bounded tests. [Two allocator parameters](adr/0216-record-allocators.md) keep direct owners separate. Run `cargo test --locked record_arenas` for both field orders and both allocation failures. |
| Verified | [Deferred cleanup](adr/0287-deferred-record-release.md) accepts two allocator arguments for [a record that owns both fields](../tests/programs/deferred-parcel.alu). | Run `cargo test --locked deferred_parcel`. Grow both fields after scheduling cleanup. Fail either growth or the second write. Check which blocks each allocator releases before reset. Reject swapped or duplicate handles and a competing move. |
| Partial | [Rust imports](adr/0090_rust_support/README.md) cover reviewed core calls, byte visitors and selected owners. [Verification](adr/0100_formal_verification/README.md) covers checked graphs and finite traces. | Run [Rust package tests](../tests/packages/rust.rs) and [finite replay](../tests/finite.py). Require changed echo opcodes to fail. Lean checks [independent fragment sessions](../examples/websocket/model/FragmentCases.lean) across arbitrary finite interleavings. The [dispatch test](../tests/dispatch.py) checks recorded frames on one and two workers. A proof for every native dispatch remains open. |
| Verified | A [foreign Rust function](adr/0288-rust-optional-byte.md) can return `Option<u8>`. Inspect the result with `if let Some(x) = &saved` and consume it with `let Some(x) = move saved else { ... };`. | Run `cargo test --locked --bin alunan --test packages rust_option_u8`. Preserve all 256 bytes, leave the slot untouched on `None` and abort on tag 2. Reject a local enum named `Option` and a signature that changes outside rustdoc. |

## P2. Extend the supported subset

| Status | Work and boundary | First acceptance case |
| --- | --- | --- |
| Verified | [Native listing](adr/0174-directory-listing.md) and [two-level traversal](adr/0189-directory-walk.md) cover one managed root. Reading a name grants no access to the named file. | Run `cargo test --locked directory_` and `sh tests/linux.sh`. Require inspection and descent grants. Report deleted entries by name, reject a substituted symlink and close both cursors on failure. For [managed file lookup](adr/0029-scoped-io.md#native-directory-grants), distinguish a real append from a sync test using a supplied descriptor when Linux lacks `openat2`. |
| Verified | [File replacement](adr/0175-file-publication.md) requires matching create, rename and sync grants for a managed local directory. | Run `cargo test --locked publication_requires` and `sh tests/linux.sh`. Compare old contents before rename, new contents after failed directory sync and a reused name after an uncertain rename. |
| Verified | [Supervised child](adr/0173-supervised-child.md) runs a single granted executable on the native launch thread. | Run `cargo test --locked supervised_child` and `sh tests/linux.sh`. Distinguish launch failure from exit 127, reject direct signalling and count terminal waits on cancellation. |
| Verified | [Descriptor transfer](adr/0205-read-only-descriptor-transfer.md) passes one read-only descriptor inside a process. Both ends share the file offset. | Run `cargo test --locked descriptor_transfer` and `sh tests/linux.sh`. Reject mismatched grants and writable handles. Close every delivered descriptor on truncation. Linux supplies the flag. The macOS fixture injects it. |
| Verified | [Shared memory](adr/0219-read-only-shared-memory.md) supports atomic byte reads within one granted range of a fixed-size System V segment. Reads can see different versions. | Run `cargo test --locked shared_memory` and `sh tests/linux.sh`. Reject writes and out-of-range reads. Check one detach on success, failed setup and cancellation. |
| Verified | [WASI input](adr/0176-wasi-input.md) reads one file on 0.2.12 and [0.3.3](adr/0209-wasi-file-stream.md). [TCP exchange](adr/0221-wasi-loopback.md) accepts an exact IPv4 loopback grant on both versions. | Run `python3 -Bu tests/wasi.py` for foreign grants, path escapes, short reads, disposal and exact imports. On 0.3.3 require a late filesystem error to override a partial read or overflow. Require a denied peer to observe no connection. The Wasmtime CLI relies on the adapter for peer checks. For [0.3.3 streams](adr/0238-wasi-loopback-streams.md), reject a late reset after a full reply. The [optional host](adr/0282-wasi-loopback-host.md) checks the destination independently. Run the [two-listener test](../hosts/wasi-loopback/README.md#check-both-targets-with-local-listeners) on both versions. Remove the guest check, grant the other port and require both listeners to stay idle. |
| Verified | [Scoped workers](adr/0082-scoped-parallelism.md) can [read](adr/0178-worker-buffer.md) or [edit](adr/0213-mutable-worker-loan.md) a buffer until join. | Run `cargo test --locked --test packages worker` and `sh tests/linux.sh`. Reject live aliases and check one release after cancellation or failed startup. A failed join must abort before parent access. |
| Verified | Split initialized bytes [once](adr/0237-split-worker-loan.md), [evenly](adr/0279-partition-worker-loan.md) or at [caller-selected offsets](adr/0285-worker-cuts.md). | The same worker tests check simultaneous writes. Three balanced ranges turn `abcde` into `AABBC`. The [record test](../tests/library/cut-workers.sh) checks `A\|BB\|CCC\|` after cuts at 2 and 5. Reversed or out-of-range cuts must start zero workers. A failed third start must leave the input intact. |
| Partial | [Weather](../examples/weather/verify.py) exercises WASI and virtual Chip A. The board lends fixed devices. | Run the linked board traces. [DMA](adr/0223-scoped-event-dma.md) must block reuse until acknowledgement. Check three cancellation schedules and reject early CPU access. Physical timing and nested interrupts need hardware evidence. |
| Partial | The [Rust proof](adr/0183-rust-checksum-proof.md) checks the safe body, generated bridge and Alunan call. The [loan model](adr/0187-checksum-loan.md) covers a range in one live allocation. | Run `python3 -Bu tests/rust-proof.py`. Reject a read after release, a range crossing two allocations and a substituted token at the correct length. Native pointer provenance and lifetime remain assumptions. |
| Verified | [Vendored dependencies](adr/0217-vendored-sources.md) pin local copies of Alunan libraries and their dependencies. Ordinary path dependencies stay editable. | Run `cargo test --locked --offline --test packages vendored`. Use two versions offline, relocate the project, reject changed bytes and reject redirected paths. |
| Deferred | Registry resolution and remote downloads need a source policy. | Select two versions from an index. Require the lock to reproduce both from the cache offline and reject changed downloads. |
| Deferred | TLS, negotiated extensions and subprotocols require decisions beyond the [plain WebSocket pair](../examples/websocket/README.md). | Before enabling TLS, require explicit trust inputs and reject a wrong peer name before sending an upgrade. Keep rejecting unsolicited extensions and protocols. |
| Verified | [Two direct append files](adr/0283-record-grants.md) retain independent grants in one record. A nested file record still uses a single scope. | Run `cargo test --locked --bin alunan --test native_grep --test packages -- record_grants grant_identity`. Reject swapped grants through `pack`. If the second open fails, close only the first file. When both open, attempt each close exactly once. |
| Deferred | General closures and public foreign layouts need contracts beyond the [existing examples](../IDEAS.md). | For a foreign owner specify who releases it on each exit before adding a new layout. |

## Language and tooling proposals

The compiler supports direct `else if`, borrowed `if let`, field shorthand,
trailing commas, integer matches, `let else`, fallible byte cursors and
lending cursors. Run `cargo test --locked else_if`,
`cargo test --locked --test field_initializers` and
`cargo test --locked --test integer_match`. The [lint tests](../tests/lint.rs)
cover four default warnings, one opt-in rule and approved WebAssembly
rules for discards. These designs still await review.

| Proposed change | First acceptance test | Next boundary |
| --- | --- | --- |
| [Conditionals](adr/0226-conditionals.md) | The [branch test](../tests/programs/else-if.alu) checks statements, initializers and function tails. Both engines evaluate each reached test once. Losing the first guard invalidates the index proof. | Run `cargo test --locked if_let` for [borrowed result guards](../tests/programs/if-let.alu). A failed guard leaves the result available. [Option guards](adr/0255-borrowed-option-conditions.md) inspect `&opt`. The [cursor test](../tests/programs/if-let-option.alu) checks that two guards see the same saved byte without advancing the cursor. |
| [Field shorthand and trailing commas](adr/0228-syntax-conveniences.md) | The [constructor tests](../tests/field_initializers.rs) compare interpreted results, native output and generated C for both spellings. Calls and signatures accept trailing commas. | A single bare field needs a comma in `Label { text, }`. Keep ownership transfers explicit. Run `cargo test --locked chained_cleanup` to check release order. |
| [Integer matches](adr/0225-numeric-match.md) | [Both engines](../tests/integer_match.rs) agree with [validClose](../examples/websocket/src/frames.alu) for all 65,536 values. Overlaps point to both arms. | After `32..=4294967295`, the wildcard proves a 32-bit shift safe on wasm32. On a 64-bit target the compiler reports the missing bound. Named constants still need unambiguous syntax. |
| [Let-else](adr/0227-let-else.md) | Run `cargo test --locked let_else`. The [reader](../tests/incremental.rs) calls the second operation only after a successful first call. Both engines check [release order](../tests/support/let_else.rs) when a failure exits an attempt. | Bind `Ok(name)` or `Some(name)` from a call or an explicit move, as in `let Some(x) = move opt else { return 1; };`. Failure must exit and account for every owner. Use `match` to recover an error. |
| [Iterators](adr/0224-iterators.md) | Run `cargo test --locked value_cursor`. The [scan](../tests/programs/value-cursor.alu) stops at zero and resumes with the next byte. The checker rejects a stalled step and resets through aliases. | [Prefix](../tests/programs/prefix-cursor.alu) stops calling its input after the first `None`. [Lending](adr/0224-iterators.md#stage-4-lending-byte-pairs) yields `ab` and `bc` from `abc`. Reject a step before the last read of a derived view. |
| [Lending cursor loans](../tests/programs/lending-cursor.alu) | Run `cargo test --locked lending_cursor`. A `None` branch can reset the receiver. Both engines accept another pull after the last read on the `Some` branch. | Run `cargo test --locked --test packages task_output`. Two [writers](../tests/library/task-output.alu) retain independent views while a third peer finishes. The [pipe test](../tests/library/task-output.py) checks the bytes after resumption and cancellation. Borrowed trait results and fallible lending remain outside this prototype. |
| [Fallible cursors](adr/0224-iterators.md#stage-3-fallible-steps) | Run `cargo test --locked cursor`. The [reader](../tests/programs/fallible-cursor.alu) makes two requests on cancellation, one on exhaustion and one on body failure. The body releases its buffer before the catch. | The [finite cursor](../tests/programs/fallible-finite-cursor.alu) needs no `Stall`. Reject counter resets through a mutable trait call on a repeating path. A generic trait bound alone cannot prove progress. |
| [Extensible lints](adr/0229-extensible-lints.md) | [The WebSocket test](../tests/verification.py) requires a server proof even for client linting. Only the workspace reports both injected warnings. An open proof suppresses both. Each exception must identify one finding and give a reason. | The [pinned rule](adr/0246-project-lint-rules.md) checks up to 16,384 discards per function. A stale pin, forbidden import or exhausted budget gives status 2. Rules cannot inspect helper bodies or diagnostic text. |
| [Default lints](adr/0231-default-lints.md) | The [header example](research/clippy-and-dylint.md#a-passing-program-can-hide-two-mistakes) reports both `end = end` and `end != end` even though the program exits 0. Separate branches stay quiet. A bad index fails before linting. | The [policy example](adr/0231-default-lints.md#prototype) denies a discarded result only in `lint`. Expect status 1 for denial, 0 with one exact exception and 2 after moving the statement. |

## Evaluate MLIR on the WebSocket masking loop

The [masking benchmark](adr/0801-websocket-mask.md) checks each object
against the same reference bytes before timing it. On arm64 macOS a
four-byte C specialization produced packed XOR instructions. This
measurement covers the loop on a hot buffer. It leaves WebSocket
throughput and CPU time per frame open.

The [first paired run](adr/0900-checked-mask-mlir.md#paired-masking-results)
used the same input and driver for all four objects. At 16 KiB, median
throughput reached 43.46 GB/s through MLIR and 54.96 GB/s through
specialized C. Keep both in the comparison. Measure time spent masking
in the real peers before tuning this loop further.

Use [ADR 0254](adr/0254-mlir-backend.md) to test the first optimization.
The [migration plan](post-wave-6.md#wave-11-switch-supported-targets-to-mlir)
supersedes the proposal's choice of backend. The
[Mojo study](research/mojo-mlir.md) traces KGEN through LLVM and shows
how a standalone C specialization already produces vector XOR. Keep the
[checked graph](adr/0036-compiler-architecture.md), the
interpreter and the [working C backend](adr/0039-native-backend.md).
The [matcher experiment](research/native-backends.md#measurements)
compared handwritten LLVM IR with C. It did not measure MLIR.

1. **Establish the baseline.** Trace [`xorCycle`](../src/library/bytes.alu)
   from [`sendClient` and `readPayload`](../examples/websocket/src/frames.alu).
   Reproduce the [missed vectorization](research/native-backends.md#websocket-masking-baseline).
   Compare optimized C today, C specialized for a four-byte mask,
   direct LLVM IR and staged MLIR. Keep a generic fallback for other
   nonempty keys. Use the same target, optimization level and inputs.
   Profile both peers first. If eliminating copy and mask work entirely
   could save less than 10% of CPU time per frame, skip further tuning
   of this loop and measure the next significant cost.
2. **Check semantics first.** Compare every output byte with the
   interpreter and both C variants, including the [codec vector](../tests/library/codecs.alu).
   Test empty input, misaligned starts, SIMD blocks and every scalar tail,
   frame boundaries, and 16,383, 16,384 and 16,385 bytes. Check whole
   messages across chunks. A full client chunk contains 4,096 complete
   mask cycles. Simulate a split after five bytes within a frame.
   The next byte must use the second key byte. A new frame starts over.
   Extend Lean export to the nonempty key refinement and byte XOR.
   Relate the checked loop to the actual lowering plan. Prove the
   index and mask phase at vector and scalar loop exits at both word
   widths. Mutate the phase, a shuffle lane, final store and tail bound.
   Require the proof or differential test to detect each change. Keep
   host calls, cleanup order and source spans observable.
3. **Measure build and runtime costs.** Separate checking, lowering, optimization,
   object generation and linking for clean, unchanged and single-edit
   builds. Measure the mask loop and the real client and server against
   [independent peers](../examples/websocket/verify.py) under concurrent
   load. Record throughput, latency, code size and peak build memory.
   Compare with the fastest correct C variant. Check whether `copyBytes`
   can use the same conversions while preserving the untouched suffix.
4. **Decide whether to keep the specialization.** Apply the
   [proposed budgets](adr/0254-mlir-backend.md#measurements-and-decision)
   to this optimization alone. Seek at least 10% less median CPU time
   per frame and at most 10% extra median time from edit to executable
   on arm64 and x86-64. Drop the specialization if a simpler lowering
   ties it, the full workload shows no gain above noise or a required
   check weakens. Continue the MLIR migration with the simpler correct
   lowering. Record target gaps, costs and remaining trust before
   changing any default.
