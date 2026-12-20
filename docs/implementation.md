# Compiler implementation checklist

Start with the [build and run commands](../README.md#run-the-grep-matcher).
Run `cargo test --locked` from the repository root. If CMake is missing
and you have uv, prefix the Cargo command with `uv run --no-project --with cmake`.

Follow the [ownership correctness roadmap](ownership-correctness.md) for
checks that span multiple language decisions.

## Package and host checks

Use the [current coverage table](language-completeness.md#current-implementation)
to find the supported subset of ADRs 0065 through 0086. The
[WebSocket applications](../examples/websocket/README.md) cover
native concurrency, grants, protocol handling and cleanup. The
[weather workspace](../examples/weather/README.md) covers core-only
drivers, components and virtual firmware.

## Repository search

- [x] Run `cargo test --locked --test generic_types` for
      [generic value parameters](adr/0300-ordinary-type-parameters.md).
      Compare interpreted and compiled calls with different field types.
- [x] Grow a [sequence of match records](adr/0380-typed-sequences.md). Keep prior elements on failure,
      reject stale views and release once on early return.
- [x] [Replace a record in place](adr/0381-sequence-assignment.md) after proving the index is initialized.
- [x] [Search explicit files and stdin](adr/0330-literal-search.md).
      Follow the [build and verification commands](../examples/search/README.md).
      Match across reads, finish a partial line and return 2 for a failed
      open after a hit.
- [x] Search the [entire snapshot](general-purpose.md#literal-search-baseline)
      under a single root. Require separate listing and reading authority.
      Compare output order as well as matched bytes and status.
- [x] Run `alunan test --locked` and `alunan test --locked --filter testLiteralMatch`
      in `examples/search`. Check that [package tests](adr/0340-package-tests.md)
      run and [formatting](adr/0350-source-formatting.md) includes their source.
- [x] Run `cargo test --locked --test packages search_text::` for
      [field and rendering checks](adr/0310-search-bytes.md).
- [x] Run `cargo test --locked --test packages directory_tree` and
      `sh tests/library/tree-provider.sh` for [recursive reads](adr/0320-recursive-directory-walk.md).
      Check missing grants and close all live cursors on cancellation.
- [x] Exercise [a caller-supplied byte pattern](adr/0360-rust-byte-patterns.md)
      with `cargo test --locked --test packages rust_pattern`. The Rust
      package has a separate lock and authority from literal search.
- [x] Run [output checks](../examples/search/README.md#check-the-output-modes)
      on stdin and explicit files. Test filenames containing invalid UTF-8 on Linux.
- [x] Run `alunan test --locked` in [search-filters](../examples/search-filters/README.md).
      Compare the [caller](../examples/search-filters/verify.py) with ripgrep.
- [x] Apply those filters in [recursive search](adr/0332-recursive-selection.md). Check that the selected paths
      and statuses agree, including nested overrides and denied reads.
- [x] Compile [one regex per search](adr/0361-streaming-regex-search.md). Exercise a match at offset zero, a
      miss, an invalid pattern and a later read failure. Check the owner
      release count and keep literal builds independent of Rust.
- [x] Test [Unicode scalars and raw bytes](../examples/search-regex/README.md#choose-unicode-or-raw-bytes) separately on invalid UTF-8.
      Document which Unicode operations the selected matcher supports.
- [x] Compare [one and two workers](adr/0333-parallel-search.md) on the same snapshot. Force
      different completion orders and interrupt a blocked writer.
      Count joined workers and open files. Check the batch size and report
      elapsed time and peak resident memory.

## Task runner

Use the [build tasks](general-purpose.md#wave-2-run-the-build) as the
first caller. Each step below can fail independently.

- [x] [Decode](adr/0400-task-manifests.md) tool names, argument lists, dependencies, input and output
      paths and explicit environment entries. Report malformed fields at
      the offending bytes before any task starts.
- [x] [Resolve](adr/0401-task-graph.md) forward references, reject duplicate edges and cycles,
      and run a diamond graph with either sibling finishing first.
      Failed prerequisites and cancellation must prevent launch.
- [x] [Return a payload enum in Ok](adr/0403-payload-enum-results.md).
      Check moves, borrows and exhaustiveness in both engines.
- [x] [Return the task index only on `Start`](../examples/task-graph/src/schedule.alu).
      Check `Wait` and `Done` in the serial, parallel and cached runners.
- [x] [Plan the example manifest](adr/0404-task-planning.md). Compare
      the order in both engines and reject a malformed graph before
      emitting a task name.
- [x] [Prepare arguments and explicit environment entries](adr/0407-task-command.md).
      Compare individual commands with direct execution.
- [x] Run a [granted executable](adr/0402-granted-tools.md) with arguments and a bounded output
      capture. Fill both pipes beyond capacity, cancel the job and
      check that the child was reaped and the descriptors closed.
- [x] [Check every request](adr/0411-task-execution.md) before launching the first job. Run the
      [package commands](../examples/task-config/tasks.toml) in dependency order.
      Propagate the exit status and skip dependents after a failure.
- [x] [Supervise two granted commands](adr/0406-tool-pair.md). Deny the
      second request before starting the first. Check both exit orders.
- [x] [Run independent siblings together](adr/0412-parallel-tasks.md).
      Drain both output streams from each child, cancel pending jobs
      and reap every started child.
- [x] Compare [task keys](adr/0405-task-keys.md) with an independent
      encoder. Verify the affected tasks after nine edits.
- [x] [Read declared files](adr/0409-task-inputs.md) under separate
      tool and project grants. Detect edited, removed and denied files.
- [x] [Invalidate a cache entry](adr/0410-task-cache.md) and publish its
      replacement. Test an interrupted write and a stale or damaged record.
- [x] [Connect both steps to the runner](adr/0413-incremental-tasks.md).
      Publish only after a successful command and a fresh check of its
      declared outputs.
- [x] [Skip current outputs](../examples/tasks/verify_cached.py) on an
      unchanged run. Change an input, the tool or one task definition
      and check exactly which tasks rerun.
- [x] [Extract `cancel` and `finish`](adr/0408-task-machine.md).
      Check pending and running tasks separately. Mutate the state update
      while preserving the return value.
- [x] [Extract `claim` and `ready`](adr/0416-task-eligibility.md) with the dependency
      callback. Reject a claim after cancellation or a failed prerequisite.
- [x] [Index task names and dependencies](adr/0415-task-index.md) once. Compare planned order and
      error offsets against the callback implementation. Check duplicate
      names, forward references, missing names and cycles.
- [x] Use the indexed preview for `tasks` and keep execution grants unchanged.
- [x] [Fold task edges and ranges](adr/0301-copy-record-slices.md) with
      one generic loop. Change the callback and compare both engines.
- [ ] Use the index to exercise the remaining generic iterator operations.
      Compare allocation failures and cleanup across both engines.

## Document client

- [x] [Decode response framing](adr/0500-http-response-framing.md).
      Compare split reads and pipeline boundaries with an independent
      HTTP implementation. Deliver partial chunks before the next read.
- [x] [Select and export issue records](adr/0510-document-records.md).
- [x] [Distinguish a decoded issue from end of input](adr/0511-record-payloads.md).
      Compare JSON and CSV bytes and reject malformed input before output.
- [x] [Fetch a document](adr/0501-fetch.md) from a
      [named peer](adr/0502-tcp-authority.md). Verify request bytes,
      separate grants, denied destinations, deadlines, cancellation and close.
- [x] Pass a complete decoded body to the exporter. Keep stdout empty
      on truncation or a malformed record.
- [x] [Measure peak memory](adr/0501-fetch.md#slow-consumer) under a slow consumer.
- [x] [Follow redirects on the same origin](adr/0503-fetch-redirects.md). Verify that a different destination receives no connection.
- [x] [Stream a PUT from stdin](adr/0504-streaming-put.md). End the body only on clean input and require a 204 response and successful close.
- [x] [Reuse one connection](adr/0505-batch.md). Have the peer wait for all eight requests before replying.
- [x] [Reproduce the Rust TLS build refusal](adr/0520-rust-tls-client.md)
      with the locked client and provider graphs separately.
- [x] Check [a standalone TLS client](adr/0521-native-tls-records.md)
      against an independent peer. Count request bytes on each failure.
- [x] [Check the static TLS build](adr/0522-static-tls-provider.md) on arm64 macOS. Verify the archive hashes, final imports and refusal of initial seeding and reseeding.
- [x] [Remove directory and environment imports](adr/0523-tls-client-inputs.md)
      from the standalone client. Verify the linked import list and repeat
      the peer and entropy checks.
- [x] [Check the standalone TLS link](adr/0524-tls-admission.md) on arm64 macOS.
      Reject changed inputs, missing approval and unreviewed imports.
- [ ] Admit an optional native TLS provider with explicit build inputs,
      entropy, clock and trust grants. Preserve the default host imports.
- [ ] Check HTTPS identity with an explicit trust root. Reject a wrong
      name or issuer before sending application data.

## Durable store

Use the [store](general-purpose.md#wave-4-recover-a-durable-store) to
test which transactions survive a restart. Keep the reference history
independent of the log decoder.

- [x] [Encode puts and deletes](adr/0600-store-log.md) in one transaction.
      Cut the log at every byte and compare the recovered history with complete transactions.
      Distinguish an incomplete tail from a corrupt record.
- [x] [Read a value at its offset](adr/0610-positioned-file-reads.md) under an existing file grant.
      Preserve the file position used by sequential reads.
- [x] [Read through a rename](adr/0670-store-query.md). The open file and
      the index must describe the same log generation.
- [x] [Index keys and value offsets in byte order](adr/0630-store-index.md). Check replacement,
      deletion, duplicate keys and allocation failure.
- [x] [Commit to a real file and reopen it](adr/0620-store-commit.md). Interrupt writes, syncs and
      acknowledgements. Document the guarantees required of the filesystem
      and the possible outcomes of an interrupted commit.
- [x] [Publish a replacement](adr/0650-store-publication.md) while two
      readers hold the old file. Interrupt writes, syncs and rename.
- [x] [Build a compact log](adr/0660-store-compaction.md) from the live index. Check key
      and value equivalence before publication and after the next commit.
- [x] [Prove recovery for accepted traces](adr/0640-store-recovery.md).
      [Compare both engines](../tests/store_recovery.py) at every cut of
      a three-frame log. Reject a delete decoded as a put with an empty value.
- [ ] Connect the proof to the decoder for arbitrary inputs. Keep the
      filesystem assumptions explicit.

## Issue tracker and developer tools

The [tracker](general-purpose.md#wave-5-serve-an-issue-tracker-and-build-the-tools)
needs one observable result across the service, database and live clients.

- [x] [Decode create, read and edit requests](adr/0720-issue-routes.md).
      Reject missing versions at decoding and stale versions in storage.
- [x] [Frame a request](adr/0730-issue-http.md) over loopback. Reject
      duplicate fields and incomplete bodies. Serve a second peer while
      the first waits for a timeout.
- [x] [Verify missing and stale versions through HTTP](adr/0733-issue-tracker.md).
      Race two edits and compare the one committed event with the reply.
- [x] [Save an edit and its notification](adr/0710-issue-storage.md) in one SQLite transaction. Reopen
      after interruption and verify that both changes survived or neither did.
- [x] [Check the caller's role](adr/0731-issue-service.md) before launching
      storage. Compare the reply with the committed event after racing edits.
- [x] [Issue reader and editor roles](adr/0732-issue-sessions.md).
      Deny both at expiry and discard them on restart.
- [x] Authenticate callers and enforce permissions on reads, writes and live
      subscriptions. A denied edit must leave both the issue and event log unchanged.
- [x] [Observe one message for the winning edit](adr/0734-issue-live.md)
      on a second client. Restart with saved data and shut down with a slow peer.
- [x] [Configure HTTP limits and record tracker events](adr/0735-issue-telemetry.md).
      Compare one edit with two sends. Exclude credentials and request data.
- [x] [Report original source ranges](adr/0700-check-diagnostics.md) for a
      saved file. Check edits, related locations and repairs across modules.
- [x] [Display diagnostics in Vim](adr/0701-saved-diagnostics.md).
      Clear stale marks on change and discard a delayed reply.
- [x] [Navigate to imported functions and complete public imports](adr/0702-saved-navigation.md)
      in a saved package. Reject stale replies and private names.
- [x] [Watch selected dependencies in Vim](adr/0703-saved-dependencies.md).
      Replace and repair a dependency while leaving the caller unchanged.
- [x] [Inspect the issue decoder and library effects offline](adr/0704-api-docs.md).
      Refuse private paths, stale locks and packages that fail checking.
- [x] [Catch a discarded tracker reply](adr/0705-issue-lint.md).
      Require approval for a changed rule and leave ordinary checks independent.

## Compiler measurements

- [x] [Measure clean, unchanged and edited builds](adr/0800-application-build-phases.md)
      of search, tasks and both WebSocket commands. Separate native compilation
      from linking. Compare output and diagnostics after deleting the cache.
- [x] [Skip Clang and ld on eligible unchanged builds](adr/0901-unchanged-native-builds.md).
      Restore a deleted executable, reject stale inputs and check the linked
      image on every build.
- [x] [Trace repeated server checks](adr/0902-websocket-checking.md) and
      compare a rejected edit and its repair with clean replays.
- [x] [Reduce proof work in the IPv6 parser](adr/0903-uri-cost.md).
      Compare each host with an independent decision and measure the full server.
- [ ] Meet the 500 ms cold check budget without rejecting valid guarded reads.
- [ ] Meet the 50 ms unchanged server budget. Measure the cost of checking
      the toolchain identity on a cache hit.
- [x] [Establish the masking baseline](adr/0801-websocket-mask.md). Check
      scalar tails, misaligned starts and key rotation across split reads.
- [x] [Compare one checked call through MLIR and C](adr/0900-checked-mask-mlir.md).
      Verify all four objects before collecting the 96 paired samples.
- [x] [Run both comparisons together](../scripts/mlir/README.md). Check
      the selected loop, compiler digest and revision across the reports.
- [ ] [Evaluate the masking loop](roadmap.md#evaluate-mlir-on-the-websocket-masking-loop)
      against optimized C. Report application performance and build cost
      alongside MLIR as each [target migrates](post-wave-6.md#wave-11-switch-supported-targets-to-mlir).

- [x] [Compare scalar control flow across three engines](adr/1300-checked-scalar-mlir.md).
      Test signed and unsigned comparisons, branch joins and calls.
      Reject operations outside the supported subset.
- [x] Check the [target and word width](adr/1300-checked-scalar-mlir.md)
      before either MLIR reader translates a saved graph.
- [x] [Pass a live argument count](adr/1301-runtime-arguments.md) through
      the task status guard. Check the full result before mapping it to an exit code.
- [x] [Prove masking correspondence in Lean](adr/1302-mask-correspondence.md)
      for the recognized loops. Reject a changed shuffle lane even when both
      programs exit successfully.
- [x] [Lower guarded argument reads](adr/1303-argument-bytes.md) at constant
      indices. Check the first byte against the interpreter and optimized C.
- [x] [Scan one argument](adr/1304-indexed-scan.md) with a loop index.
      Check the bound before loading each byte and test the first `=`.
- [x] [Pass a borrowed byte slice](adr/1305-borrowed-slices.md) through MLIR
      calls with its own length. Test empty and short ranges.
- [x] Check [variable slice endpoints](adr/1306-dynamic-slices.md) before forming the borrowed range.
- [x] Generate [LLVM objects](adr/1307-llvm-objects.md) directly from checked programs.
- [x] Lower [Alunan MLIR](adr/1308-alunan-mlir.md) through the LLVM dialect
      on arm64 macOS and the Thumb weather board. Compare with C.
- [ ] Verify a clean install with `alunan-opt` and the matching LLVM and MLIR tools
      before making MLIR the default on a supported target.

## Language comparison

- [x] [Freeze ten prompts and check the evaluator](adr/1000-agent-tasks.md).
      Export the 30 projects and verify that the runner detects a leaking
      starter in each language.
- [x] [Unify the comma rule for variants and arms](adr/1001-language-audit.md).
      Keep the empty-list diagnostics and show the scheduler’s missing byte slice.
- [x] [Show where the owner was declared](adr/1002-loan-origins.md).
      Check the write, last use, borrow and parameter ranges in the scheduler.
- [x] Run the [30 fresh attempts](adr/1003-agent-baseline.md). Report failures and timeouts alongside
      passing submissions. Preserve the first diagnostic and repair.

## Library boundaries

- [x] [Inventory reserved roots, implicit names and public paths](adr/1100-library-inventory.md).
      Check imports and record the caller search at a fixed revision.
- [x] [Check registered exports against the reviewed inventory](research/library-inventory.md#review-changes-to-compiler-exports).
      Reject an unlisted path, changed symbol, namespace or registration table.
- [x] [Build Base64 outside the source tree](adr/1101-base64-package.md).
      Check missing dependencies, short writes and both engines.
- [x] Migrate WebSocket handshakes, session issuance and codec tests.
      Compare host grants, refresh the five affected locks and retire
      the compiler export. The inventory then reported 249 paths.
- [x] [Separate the ordered collection from log replay](adr/1102-ordered-bytes.md).
      Check allocation refusal, deletion, slot reuse and byte ordering.
- [x] [Import file reads from a locked package](adr/1103-file-reader-package.md).
      Compare the store and search grants. Exercise read and close failures.
      Retire the built-in `std::fs::readFile` after migrating the callers.
- [x] [Restore two versions from a private index](adr/1104-local-package-index.md).
      Review transitive inputs and grants, then run offline without the index.
- [x] [Extract byte field operations](adr/1105-byte-fields.md).
      Check the five functions in a locked caller outside the checkout.
- [x] Migrate eight field callers, compare grants and retire all five
      built-in paths. Check the 19 affected lockfiles.
- [x] [Measure linked code and install offline](adr/1106-package-footprint.md).
      Compare core with an unused locked dependency and run both client
      versions after removing the compiler, sources and package index.
- [x] [Package the handshake digest](adr/1107-handshake-digest.md) and
      test the output length and raw bytes in a relocated caller.
- [x] Move both digest callers, refresh three locks and retire
      `core::encoding`. Compare host grants across all five binaries.

## Language reference and conformance

- [x] [Check the first reference cases](adr/1200-language-reference.md).
      Compare diagnostics on the host and both WASI profiles. Compare
      interpreter and native output, including a change that preserves status.
- [x] [Check moves, loans and cleanup](adr/1201-ownership-conformance.md).
      Observe which allocation is released when the next acquisition fails.
- [x] [Check declared effects and actual grants](adr/1202-effect-conformance.md).
      Observe stdin and both log files when the command exits 2.
- [x] [Check imports and locked package names](adr/1203-module-conformance.md).
      Relocate the client and change a dependency without changing its version.
- [x] [Check scoped workers and joins](adr/1204-worker-conformance.md).
      Compare the parent bytes and cleanup after cancellation or start failure.
- [x] [Check recoverable errors](adr/1205-error-conformance.md).
      Compare the rejected row and emitted prefix on two failures with exit 1.
- [x] [Check grammar and precedence](adr/1206-grammar-conformance.md).
      Locate syntax errors and compare printed values after regrouping.
- [x] [Check inference at the caller](adr/1207-type-conformance.md).
      Test literals, local bindings, record constructors and named callbacks.

## Check and run grep

- [x] Parse the [runnable matcher](../examples/line.alu) directly from source.
      A test compares `Output`, `report` and `matches` with [the pilot](../examples/grep.alu).
- [x] Define `Output`, `Terminal` and `BrokenPipe` in Alunan. [Test handler
      selection](../src/adr_0001_typed_effects/tests.rs) through helpers, nested
      scopes and multiple operations. Check every method and its requirements.
- [x] [Capture output in Alunan](../examples/capture.alu) with a borrowed byte
      array and counter. [Check](../src/adr_0063_stateful_handlers/tests.rs)
      nested requests, exclusive access, capacity errors and stale index bounds.
- [x] Generate the parser with LALRPOP. [Test semicolons, tail expressions
      and recovery](../src/adr_0062_parser_architecture/tests.rs). Reject
      the whole file if the lexer or parser recorded an error.
- [x] Check function arguments, return values and declared effects before execution.
      Reject an undeclared write even in a helper or an unreachable branch.
- [x] Check [allocation effects](../src/adr_0004_allocation/tests.rs) across
      helpers and handlers. Reject requests through the wrong allocator.
- [x] Reject five unsafe edits to the scan loop. Check the index, subtraction,
      addition and counter increments against the guards that reach them.
- [x] Substitute an in-memory writer and a failing writer. Verify that `?`
      skips the second write and `discard` allows it.
- [x] Run the [compiler tests](../src/adr_0036_compiler_architecture/tests.rs)
      and [command tests](../tests/cli.rs) in debug and release builds.

Check and run call [compile](../src/adr_0036_compiler_architecture/mod.rs).
The [lexer](../src/adr_0062_parser_architecture/lexer.rs) supplies tokens
to the [generated parser](../src/adr_0062_parser_architecture/grammar.lalrpop).
[Signature resolution](../src/adr_0036_compiler_architecture/resolve.rs)
checks type and effect names. [Lowering](../src/adr_0036_compiler_architecture/lower.rs) checks
types and effects and builds a control-flow graph for each function.
The arithmetic checker and [interpreter](../src/adr_0036_compiler_architecture/interpret.rs)
read that same graph.

## Stream input

- [x] Run [the streaming matcher](../examples/stream.alu) once per stream.
      Borrow a fixed array across a helper and an input handler. Check the
      returned count against the destination length.
- [x] [Test](../src/adr_0064_streaming_input/tests.rs) matches split across
      short reads, a final line without a newline, read and write failures,
      and a stateful replacement for stdin. Reject overlapping mutable
      arguments and out-of-bounds slices.
- [x] Require `Stall` for the stream loop and propagate it through calls.

The [runner](../src/adr_0000_first_compiler.rs) calls
[one root main](adr/0072-program-entry-points.md). The grep examples
request raw arguments and an allocator. They validate the pattern and
set the exit status. [visitLines](../src/library/visitLines.alu)
borrows complete lines and buffers partial lines across reads.
Rust allocates the interpreter frames and their arrays outside Alunan's
effect checks. Exit status is 0 for a match, 1 for no match and 2 for an error.

## Grow split lines

- [x] Borrow complete lines from the read buffer. Grow partial lines with
      [`appendGrowing`](../src/adr_0004_allocation.rs) and reuse capacity.
      Verify zero requests on complete lines and match beyond 1 MiB.
- [x] Pass allocator identities through generic functions and handler
      captures. Require `Alloc<A>` and `Free<A>` for growth.
- [x] [Lower cleanup](../src/adr_0036_compiler_architecture/lower/buffers.rs)
      at block exits, returns and `?`. Reject leaked and double-freed owners.
      Count releases after read, allocation and write failures.

## Execution order and evidence

At `65e506e`, all 58 unit tests and six CLI tests passed in debug and
release. Formatting and Clippy passed. With `bark\noak\n` and pattern
`ark`, line and stream printed `bark`. Capture retained the bytes.
At that revision the [full pilot](../examples/grep.alu) failed at its first type alias.
Both engines now run it unchanged.
The [experiments](research/) include handwritten backends, a Salsa edit
model and separate loan and solver probes. Their results do not establish
compiler coverage. The [syntax audit](complexity-audit.md) uses a preserved
draft from before semicolons.

Repeat the baseline from the repository root.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release
cargo build --locked --release
for f in examples/*.alu; do
    target/release/alunan check "$f" &&
        printf 'bark\noak\n' | target/release/alunan run "$f" ark
done
```

A separate checkout at `b011e30` passed 783 tests in each profile,
all examples, and 14 system grep comparisons plus six argument cases
per engine. The [program corpus](research/pilot/corpus.py) passed
1,048 execution comparisons and 213 expected rejections at that revision.
See [the distribution checks](../scripts/build-macos.sh)
for the packaged compiler.

### Pilot work log

- [x] Decode byte literals once. Reject bad escapes and out-of-range
  indices. Run `cargo test --locked adr_0025`.
- [x] Lower nested `break` to the nearest loop exit. Release only inner
  owners. Run `cargo test --locked break_releases`.
- [x] Resolve aliases and flatten error unions. Run `cargo test --locked union_members`.
- [x] Check predicate guards
  against the exact argument on every incoming path.
- [x] Check exhaustive `match move` arms and reject reuse of the input. Run `cargo test --locked result_arms`.
- [x] Join branch values. Trace loans through local views. Reject moving
  `pending.clear()` above `report`.
- [x] Pass raw arguments and checked host services to Alunan. Execute the
  [byte and failure cases](grep.md) with one-byte and eight-byte reads,
  full reads, failing writers and a counting allocator. Run
  `cargo test --locked grep_pilot`.
- [x] Generate C11 from the same checked graph. Compare both engines,
  including injected failures and sanitizer runs. Run
  `cargo test --locked --test native_grep` on arm64 macOS.
- [x] Repeat from a clean checkout. At `a71b89b`, a local clone built
  with `uv run --no-project --with cmake cargo build --locked` in 105 s.
  Both commands ran the pilot. All 82 tests passed in that checkout.
  Its native executable passed 14 comparisons with system grep and six
  argument checks. The host had a populated Rust toolchain cache.

### After the pilot

- [x] Reject loops that reset counters in a conditional initializer and
  helpers that declare input without requesting it.
- [x] Resolve `from` by parameter position. The [return-view program](../tests/programs/return-view.alu)
  changes its pattern while the result still borrows the line. Moving
  the line mutation above the print fails. Run `cargo test --locked result_lifetimes`.
- [x] Resolve aliases in typed locals and read contracts. Run
  `cargo test --locked aliases_apply`.
- [x] Compare native and interpreted local handlers. Run
  `cargo test --locked native_local_handlers`.
- [x] Measure [pilot build and runtime baselines](research/pilot-baseline.md).
- [x] Share one proof budget across a function. Run
  `cargo test --locked exhausted_budget` and `alunan check examples/grep.alu --trace`.
- [x] Reuse successful arithmetic proofs across compiler invocations.
  Run `cargo test --locked --test incremental`.
- [x] Track repeated Boolean choices in conditional borrows through `if`.
  Run `cargo test --locked adr_0053` and `cargo test --locked conditional_borrows`.
- [x] Lower [Boolean matches](../tests/programs/boolean-match.alu) to the same branches.
  Run `cargo test --locked boolean_matches`.
- [x] Carry predicate evidence through compound guards.
  Run `cargo test --locked predicate_guards` and `cargo test --locked compound_guards`.
- [x] Track subslices through aliases and returned views. Reject escaping
  branch arrays. Run `cargo test --locked subslices` and
  `cargo test --locked view_last_use`.
- [x] Distinguish checked addition overflow from a byte outside the slice.
  Run `cargo test --locked checked_offsets`.
- [x] Give `?` a local result boundary. Verify nested cleanup on success,
  a failed lookup and two failed allocation sites. Run
  `cargo test --locked nested_attempts`. A failed operation can now
  reach later code. Check arithmetic on failure edges and invalidate
  counter facts on handler entry so an early exit cannot skip the update.
- [x] Copy fixed byte arrays into separate storage. Run
  `cargo test --locked aggregate_moves` and `cargo test --locked native_local_handlers`.
- [x] Transfer buffer owners into bindings and consuming calls.
  Run `cargo test --locked consuming_calls` to check leaks, stale views,
  release counts and write failures in [the sender](../tests/programs/move-buffer.alu).
- [x] Schedule buffer release on Result failures with `errdefer`.
  [Two nested owners](../tests/programs/errdefer.alu) exercise local
  recovery and function-wide errors. Run `cargo test --locked errdefer`.
- [x] Return a buffer owner with its allocator identity. Run
  `cargo test --locked returned_owners`. Both backends move the
  [returned block](../tests/programs/return-owner.alu) without another request.
- [x] Carry an owner inside Result through [propagation](../tests/programs/owned-result.alu)
  and [consuming patterns](../tests/programs/owned-match.alu).
  Run `cargo test --locked owned_results`.
- [x] Preserve [live slices across handler re-entry](../tests/programs/reentrant.alu).
  With one static slot per array the first two lines were B and B.
  Automatic C arrays gave B and A, but nine 1 MiB arrays can exhaust the stack.
  The [backend](../src/adr_0039_native_backend/frames.rs) now sums the
  local arrays and the largest nested call, including handler methods.
  Above 1 MiB the native backend reserves that bound per thread and gives
  each active call its own range. [Server tasks](adr/0089-connection-scheduling.md)
  have separate storage even below that threshold.
  Run `cargo test --locked reentrant_arrays` under ASan and UBSan,
  `cargo test --locked native_local_handlers` for both engines and
  `cargo test --locked large_fixed_arrays` for the stack limit.
- [x] Keep a known Result tag across branch joins when all definitions
  agree. [Either path](../tests/programs/errdefer-join.alu) can return
  the owner. A failed second allocation must release the first block.
  Run `cargo test --locked errdefer` for both engines and the negative cases.
- [x] [Inspect, grow and then move a buffer result](../tests/programs/borrow-result.alu).
  Track the original owner through the borrowed pattern. Reject [a stale
  view](../tests/programs/borrow-result-stale.alu) in all three commands.
  Run `cargo test --locked match_ownership` for both engines, failed
  growth, a borrowed wildcard, scalar reads and invalid transfers.
- [x] Prove complementary and transitive comparisons on immutable inputs.
  [Measure query counts and edit times](research/refinement-borrows.md#compiler-measurements).
  Check all 36 comparison pairs, equality, early exits and a zero budget
  with `cargo test --locked adr_0054_borrow_conditions`. Run
  `cargo test --locked guarded_view` for both engines and emitted branches.
- [x] Require `Suspend` at calls and handler installations. Trace
  [a missing declaration](../tests/programs/hidden-suspension.alu) through
  the handler and helper to the signature. Run
  `cargo test --locked suspension_effects` and `cargo test --locked native_local_handlers`.
  In the [native connection scheduler](adr/0089-connection-scheduling.md),
  [`park` and `switch_task`](../src/adr_0071_host_environments/network.c)
  save the connection's execution state and let the same worker run
  another connection. Run `cargo test --locked --test packages task_output`.
  With [two full pipes](../tests/library/task-output.py), a third peer
  must finish while two writers wait. Check the borrowed bytes again
  after one writer resumes and the other receives cancellation.
- [x] Forward [named callbacks](../tests/programs/callback.alu) through
  generic helpers. Test the printer, a pure function, [fallible output](../tests/programs/callback-result.alu)
  and [growth through a captured allocator](../tests/programs/callback-allocator.alu).
  Run `cargo test --locked callback_effects`. A callback invocation
  alone does not establish a stream input request.
- [x] Prove [direct tail calls](../tests/programs/countdown.alu) decrease
  unsigned arguments in declaration order. Snapshot arguments before
  rebinding them, so a swap preserves both values. Both engines use a
  loop. Run `cargo test --locked countdown` for 100001 steps, a second
  decreasing parameter, underflow and [unchanged arguments](../tests/programs/repeated-state.alu).
- [x] Check [event loops](../tests/programs/never.alu) for a normal
  return and require `Stall` on mixed paths. Run `cargo test --locked adr_0046_never`.
- [x] Stop on the [second read](../tests/programs/abort.alu). Run
  `cargo test --locked abort` to compare failure cleanup with an immediate
  exit. The interpreter reports an aborted guest separately from a normal
  return. The CLI and native executable use status 134 for `abort()`.
  That status is provisional.
- [x] Require [release or transfer](../tests/programs/handoff.alu) at
  a permanent handoff. Run `cargo test --locked handoff` for both
  paths, a second live owner, [unreachable cleanup](../tests/programs/handoff-leak.alu)
  and loops with and without a break. The interpreter checks failed
  allocation. The sanitized native host observes one request and one
  release before the process exits.
- [x] Run `scripts/build-macos.sh` to verify the extracted arm64 macOS
  package outside the checkout. Compare stdout, stderr and status with
  system grep for 14 inputs and check six argument cases in each engine.
  Run `cargo test --locked --test distribution` for missing tools and
  an executable copied away from the compiler. Both tests use the same
  Mac. Run `python3 -B tests/package-macos.py` to exclude build outputs,
  local edits and symlinks. With the sources at `1467c7d` the
  [pinned toolchain](../scripts/macos-toolchain.txt) produced a
  14,281,311-byte archive with a 36,614,736-byte compiler. All 122
  example files and the Vim script matched the committed sources.
  In a fresh extraction, the [WebSocket commands](../scripts/installed.md#build-the-websocket-example)
  echoed `hello` and the server exited cleanly on Control-C. Vim marked
  [the three suspending calls](../tests/programs/suspension.alu) using
  the installed compiler.
- [ ] Repeat on a second arm64 Mac with no developer tools installed.
- [x] Preserve two [nested scalar results](../tests/programs/nested-result.alu).
  Run `cargo test --locked nested_result` for two errors of the same
  type, separate propagation and a missing marker. The first solver
  model accepted [an invalid index](../tests/programs/nested-overflow.alu)
  after unpacking `Ok(Err(Overflow))`. It assumed the inner addition fit.
  Only extracting a scalar proves that bound now. The proof cache includes
  the distinction. Both `match` and `?` reject the invalid access.
- [x] Catch a [read-only validator](../tests/programs/panic.alu) before
  transferring a buffer. Run `cargo test --locked owned_results` for
  allocation failure, validation failure and successful transfer.
  Run `cargo test --locked panic` and `cargo test --locked mixed_calls`
  for the two equal error codes, propagation across an attempt, skipped
  frees and missing markers. [Compare three nested calls](research/panic-recovery.md#three-calls-in-the-compiler).
- [x] Widen [two enum error types](../tests/programs/enum-error.alu) with
  identically named variants. Run `cargo test --locked enum_error` for
  both engines, narrowing, duplicates and a [missing arm](../tests/programs/enum-missing.alu).
  This first implementation supports fieldless variants in errors. A
  64-bit set holds eight built-in members and up to 56 declared enums.
  The checker rejects an extra declaration before assigning it a tag.
- [x] Forward [two typed raises](../tests/programs/raise.alu) and catch
  the nearest exact type. Run `cargo test --locked typed_raise` and
  `cargo test --locked owned_results` for repeated catches, mixed
  failures, a missing handler and cleanup. [Measure the generated
  classifiers](research/typed-raise.md#generated-classifiers).
- [x] Forward [open callbacks](../tests/programs/callback-raise.alu)
  through two helpers. Run `cargo test --locked callback_exit` to
  check a missing marker, a skipped release in an unused function and
  zero propagation branches for pure callbacks. Run `cargo test --locked owned_results`
  for [allocation and validation failures](../tests/programs/callback-owned.alu).
- [x] Report [three missing facts](../tests/programs/contract-callers.alu)
  after a parameter changes, including two calls in one helper. Label
  both the return and the declaration for [two broken read promises](../tests/programs/contract-returns.alu).
  Run `cargo test --locked contract_diagnostics` for line shifts, clean
  and cached checks, unused callers and agreement across commands.
  Each function still stops at its first lowering error or failed pass.
- [x] Require [`E: NoRaise`](adr/0050-explicit-propagation.md) on
  fallible callbacks that use an effect parameter. Run
  `cargo test --locked callback` for shared parameters, forwarding
  and ordinary permissions. [Compare the declarations and emitted C](research/callback-bounds.md).
- [x] Prove that [indexed writes](../tests/programs/adjacent-write.alu)
  miss live shared views. Use offsets in the original array. Run
  `cargo test --locked disjoint_writes` for all 60 combinations of a
  half-open range and a write in four bytes. Check that a later safe
  write cannot hide [an earlier conflict](../tests/programs/overlapping-write.alu).
  Both engines preserve the original bytes. Generated C has just the
  two source comparisons. Unknown endpoints can still prevent a proof.
- [x] Read into [a mutable suffix](../tests/programs/split-input.alu).
  Check both engines on empty, short, overlong and failed input.
  Run `cargo test --locked mutable_slices` for all 100 pairs of ranges
  in three bytes, nested arguments and [two single-byte slices](../tests/programs/split-indices.alu).
  Each write reaches the original array. The native caller retains the
  three index guards and adds no overlap branch.
- [x] Track [named mutable slices](../tests/programs/named-slices.alu)
  through two levels of reborrowing and a returned view. Run
  `cargo test --locked named_slices` and `cargo test --locked native_local_handlers`.
  Reject [an overlapping write](../tests/programs/named-slice-conflict.alu)
  through the original array. Handler captures still reserve the
  entire backing array.
- [x] [Swap two bytes](../tests/programs/byte-swap.alu) through
  `&mut u8`. Use [`.ptr` and `.*`](../tests/programs/first-byte.alu)
  with explicit reads and writes. Run `cargo test --locked byte_reference`
  for both engines, [missing bounds](../tests/programs/empty-ptr.alu)
  and [overlap](../tests/programs/byte-alias.alu). The [comparison](research/byte-access.md)
  records the search and assembly results. These references work in
  local bindings and parameters. Returning an individual reference
  needs further lifetime checks.
- [x] Check [inclusive counts and strict indices](../tests/programs/count-bounds.alu)
  in parameters, local bindings, returns and handlers. Run
  `cargo test --locked refinement_aliases` to compare inline and alias C,
  check the [full-length index diagnostic](../tests/programs/count-index.alu)
  and compare cached and clean checks after a stricter edit.
- [x] Preserve the [requested index](../tests/programs/reusable-indices.alu)
  through a successful check. Use it across ordered lengths. Run
  `cargo test --locked reusable_indices` for the
  [short refills](../tests/programs/refill-index.alu), generated comparisons
  and an edit that drops the equality from the result.
- [x] [Return two disjoint mutable views](../tests/programs/split-result.alu).
  Reserve the argument until the last use of either view or a derived
  borrow. Run `cargo test --locked slice_results` for both engines,
  [overlap diagnostics](../tests/programs/split-result-overlap.alu)
  and removal of a result length promise.
- [x] Remove proof-only interpreter slots and generated C declarations.
  Run `cargo test --locked static_erasure` to compare a
  [refined count](../tests/programs/erased-count.alu) with plain `usize`.
  [Compiled callback comparisons](research/callback-bounds.md) still
  produce identical assembly.
- [x] Run `target/debug/alunan dump-ir examples/grep.alu`. Follow
  both `call report` error edges in `search` to a single release each.
  `cargo test --locked graph_cleanup` checks the current source
  positions after a line shift, handler dispatch and rejection of
  invalid programs.
- [x] Enforce read-only catches on byte references. Run
  `cargo test --locked byte_catch` for the
  [shared validator](../tests/programs/panic-shared-byte.alu) and the
  [rejected mutation](../tests/programs/panic-mut-byte.alu).
- [x] Forward [declared handler exits](../tests/programs/handler-exits.alu).
  Run `cargo test --locked handler_exits` for direct requests, forwarding,
  read-only catches and a [skipped release](../tests/programs/handler-skips-free.alu).
  Run `cargo test --locked owned_results` for [cleanup](../tests/programs/handler-owned.alu)
  after failed allocation, rejection, success and failed output.
- [x] Check [the minimum contract](../tests/programs/minimum.alu) at both
  tail branches. `cargo test --locked pure_bounds` rejects a
  [constant zero](../tests/programs/false-minimum.alu) and checks that
  alias substitution preserves each alternative.
- [x] Check [numeric helpers](../src/adr_0044_pure_functions.rs) in
  [copy bounds](../tests/programs/pure-bounds.alu). Run
  `cargo test --locked pure_bounds` to compare both guards, verify
  the erased graph and native calls, and recheck edits against a clean cache.
- [x] Run `cargo test --locked literal_bounds` for [known arguments](../tests/programs/literal-bound.alu),
  [underflow](../tests/programs/literal-underflow.alu), stale proofs
  after a transitive edit and fallback after exhausting the interpreter budget.
- [x] Validate [text literals](../tests/programs/text-literal.alu) and
  preserve loans through `bytes(text)`. Run `cargo test --locked utf8_views`.
- [x] Validate [borrowed bytes](../tests/programs/utf8.alu) and reject
  [writes during a live view](../tests/programs/utf8-refill.alu). Run
  `cargo test --locked utf8_views` for loan checks, failure offsets and
  125,193 native comparisons with Rust.
- [x] Check [slicing and search](../tests/programs/text-search.alu).
  Run `cargo test --locked text_search` for the
  [two-owner example](../tests/programs/text-search-owner.alu), both
  allocation failures, write failure, early reuse and changed lifetimes.
- [x] Build [owned UTF-8 strings](../tests/programs/string-concat.alu).
  Run `cargo test --locked owned_strings` for exact requests, atomic
  [appends](../tests/programs/string-capacity.alu), stale views, raw
  writes, failed output and cleanup in both engines.
- [x] Resolve [parameterized effects](../tests/programs/emit.alu) across
  callbacks and handlers. Run `cargo test --locked matcher_and_emit`.
- [x] Give [single-field structs](../tests/programs/line-number.alu)
  nominal identity and explicit copy rules. Run `cargo test --locked nominal_structs`
  for wrong arguments, branch moves, aliases and copied loans.
- [x] Dispatch [shared matcher methods](../tests/programs/matcher.alu)
  by type. Run `cargo test --locked matcher_and_emit` and the
  [dispatch comparison](research/trait-dispatch.md).
- [x] Limit specialization to the receiver types used by each helper.
  Run `cargo test --locked matcher_and_emit` and the
  [scaling test](research/trait-dispatch.md#which-helpers-need-concrete-copies).
- [x] Check [ID constructors](../tests/programs/positive-id.alu) and
  [byte fields](../tests/programs/refined-word.alu). Run
  `cargo test --locked library_policies` for zero, wrong IDs, missing
  guards, method access and edits to both sides of the contract.
- [x] Return and destructure [independent results](../tests/programs/try-both.alu).
  Run `cargo test --locked result_pairs` for one failed write with
  propagation, two calls when retained, different payload types and reuse.
- [x] Wrap a [single error](../tests/programs/map-err.alu) with `mapErr`.
  Run `cargo test --locked map_err` and `cargo test --locked owned_results`
  for payloads, aliases, failed I/O, ownership and index proofs. See the
  [layout comparison](research/error-layout.md).
- [x] Short-circuit `||` in [policy guards](../tests/programs/guard-or.alu).
  Run `cargo test --locked compound_guards` for precedence, skipped
  effects, error propagation and reachable facts.
- [x] Check [literal bytes](../tests/programs/literal-pattern.alu) with
  the interpreter before execution. Run `cargo test --locked literal_predicates`
  for the grep predicate, changed helpers, invalid literals and work limits.
- [x] Verify [returned byte views](../tests/programs/returned-pattern.alu)
  through helpers, callbacks and handler requests. Run
  `cargo test --locked returned_predicates` for weakened contracts,
  stale views, provider mismatches and both execution paths.
- [x] Share [identical byte checks](../tests/programs/shared-rule.alu)
  after checking both guards. Run `cargo test --locked checked_paths`
  for native call counts, cache edits and distinct declarations.
- [x] Check [each incoming view](../tests/programs/merged-pattern.alu)
  after `if` and `match`. Run `cargo test --locked merged_predicates`
  for dynamic and literal alternatives, edits and both engines.
- [x] Preserve the [Int work result](../tests/programs/work-count.alu)
  through `?`, typed attempts and independent result pairs.
  Run `cargo test --locked work_count` for range and type checks.
- [x] Compare [two-field error layouts](research/error-layout.md#two-fields).
  Run `cargo test --locked paired_errors` for same-type errors, ordered
  payloads, result conversions, failed allocation and bounds checks.
- [x] Check [finish](../src/adr_0018_finish/finish.alu) for scalar work
  values and leaf errors. Run `cargo test --locked finish_outcomes` for
  all four outcomes, close counts, missing arms and edits.
- [x] Require release or transfer of a Buffer or String returned with a
  cleanup error. Run `cargo test --locked finish_owned` for allocator
  failure, stale views, missing releases, wrong identities and both engines.
- [x] Transfer an [owned Result](../tests/programs/result-transfer.alu)
  between ordinary helpers. Run `cargo test --locked result_transfer`
  for wrong allocators and failures before the call starts.
- [x] Check [multi-field structs](../tests/programs/record-fields.alu)
  with scalar and view fields. Run `cargo test --locked record_fields`
  for evaluation order, field proofs, loans, edits and both engines.
  Calls still retain all possible sources of a returned view.
- [x] Split a [struct](../tests/programs/typed-remainders.alu) twice.
  Run `cargo test --locked typed_remainders` to check aliases, moves,
  view lifetimes, guards, field additions and both execution paths.
- [x] Track cleanup for [Buffer and String fields](../tests/programs/owned-remainder.alu)
  with one allocator identity. Run `cargo test --locked owned_remainder`
  for wrong allocators, leaks, views, early exits and both engines.
- [x] Reject [unreachable breaks](../tests/programs/handoff-dead-break.alu)
  in the arithmetic model when an event loop starts with live owners.
  Run `cargo test --locked handoff` for repeated checks and both engines.
  Opaque calls still give the model possible exits.
- [x] Check [unused forwarders](../tests/programs/callback-result-open.alu)
  that pass open callbacks to helpers returning a Result. Run
  `cargo test --locked callback_bound` for the required `NoRaise` bound.
- [x] Check [shared field permissions](../tests/programs/receiver-fields.alu)
  in methods and free functions. Run `cargo test --locked receiver_fields`
  for effects, traits, missing fields, stale views and signature edits.
- [x] Name [shared field permissions](../tests/programs/permission-aliases.alu)
  and track each borrowed input through a returned view. Run
  `cargo test --locked permission_aliases` for reordered fields, methods,
  generic effects, wrong sources and edits to a return contract.
- [x] Keep [two ranges of one array](../tests/programs/permission-ranges.alu)
  separate through a returned view. Run `cargo test --locked permission_aliases`
  to check both possible sources and writes between them.
- [x] Update [a counter](../tests/programs/mixed-fields.alu) while
  sharing the other fields. Run `cargo test --locked mixed_field_borrows`
  for alias conflicts, stale bounds, remainders and both engines.
- [x] Check [named field borrows](../tests/programs/held-fields.alu)
  across calls. Run `cargo test --locked mixed_field_borrows` for the six
  borrow cases, whole-record conflicts, loops and identical C output.
- [x] Apply [branch conditions](../tests/programs/field-choice.alu)
  to named field loans. Run `cargo test --locked conditional_fields` for
  changing Booleans, disjoint integer guards and the two execution paths.
- [x] Compare [both loan checkers](research/polonius.md) on grep and
  single-function edits. Run `cargo test --locked polonius_` to compare
  the borrow and conflict spans and test a missing dependency.
- [x] Drop dead loans on block edges. Run `cargo test --locked live_views`
  for exact diagnostics with and without pruning. Repeat the
  [release comparison](research/polonius.md) after changing the checker.
- [x] Forward raises and panics through [inherent methods](../tests/programs/method-exits.alu).
  Run `cargo test --locked method_exits` for receiver permissions and
  `cargo test --locked owned_results` for cleanup on both execution paths.
- [x] Bind [borrowed fields](../tests/programs/borrow-pattern.alu).
  Run `cargo test --locked borrowed_patterns` for permissions and last
  use, and `cargo test --locked owned_results` for cleanup with a wildcard.
- [x] Resolve [named input lifetimes](../tests/programs/named-lifetimes.alu)
  to the same sources as `from`. Run `cargo test --locked named_lifetimes`
  for handlers, changed signatures, diagnostics and identical C.
- [x] Check [stored lifetimes](../tests/programs/window.alu) on whole
  receivers. Run `cargo test --locked stored_lifetimes` for renamed and
  reordered lifetimes, two inputs and an escaping local array.
- [x] Bind [callback lifetimes](../tests/programs/callback-lifetimes.alu)
  independently at each call. Run `cargo test --locked callback_lifetimes`
  for swapped inputs, renamed binders and a mismatched implementation.
- [x] Read [storage owned by a field](../tests/programs/field-storage.alu).
  Run `cargo test --locked field_storage` for explicit dereferences,
  moves, changing permissions, both allocations and both writes.
- [x] Clear and append within capacity through [exclusive field
  permissions](../tests/programs/field-writes.alu). Grow fields through
  the owner. Run `cargo test --locked field_writes` for stale views,
  allocator mismatches, failed requests, releases and cached edits.
- [x] Allow [growth through a field permission](../tests/programs/field-growth.alu)
  that names the allocator. Run `cargo test --locked field_growth` for
  both argument orders, a caught validator and forwarding without an identity.
- [x] Name the allocator of a [method receiver](../tests/programs/method-growth.alu).
  Run `cargo test --locked method_growth` for growth after a split,
  independent destination storage and a mismatched allocator.
- [x] [Borrow the results of a pair](../tests/programs/borrow-pair.alu)
  before a move. Run `cargo test --locked borrowed_pairs` for overlapping
  borrows, two error payloads and a move on just one path.
- [x] Bind a [borrowed remainder](../tests/programs/borrow-rest.alu).
  Run `cargo test --locked borrowed_remainders` for two splits, original
  field positions, storage failures and identical C after erasure.
- [x] Apply stored lifetimes to [borrowed struct parameters](../tests/programs/window-parameter.alu).
  Run `cargo test --locked window_parameters` for swapped arguments,
  callback binders, exclusive access and handler signatures.
- [x] [Store an input beside two owners](../tests/programs/stored-allocator.alu).
  Run `cargo test --locked stored_allocator` for field writes, early
  releases and attempts to return a view of the wrong storage.
- [x] Call one root main for the stream and line examples.
  Run `cargo test --locked pattern_commands` for byte and diagnostic
  comparisons and cleanup under injected failures. Run
  `cargo test --locked standalone_entry_contract` for invalid inputs.
- [x] Compare both engines across the checked-in program corpus.
  Run `cargo build --locked --release` then
  `python3 docs/research/pilot/corpus.py` on arm64 macOS.
  At `081a9ab`, all 325 executables matched on four inputs each.
  The cases cover empty input, binary data with a final partial
  line, extra arguments and an invalid UTF-8 argument.
  All 239 negative cases gave the same diagnostic in check, run, dump-c
  and build. [The manifest](../tests/programs/rejections.txt) records
  the required first error. Every unlisted source must build and run.
  For a proof fixture, include a portable entry point like the one in
  [obligations.alu](../tests/programs/obligations.alu). Its `main`
  checks both paths through `guardedCount` and both search outcomes.
  Use the focused tests for failure injection and expected output.
- [x] Give [fixed arenas](../tests/programs/arena.alu) local allocator
  identities. Run `cargo test --locked arena_` for release before reset,
  failed growth and propagation across allocator blocks.
- [x] Expand [effect aliases](../tests/programs/effect-sets.alu) before
  checking calls, handlers and callbacks. Run `cargo test --locked effect_sets`
  for alias cycles, widening a contract, failed allocation and output.
- [x] Resolve [associated byte constants](../tests/programs/policy-constants.alu)
  on nominal policy types. Run `cargo test --locked policy_constants`
  for alias identity, handler choice, literal proofs and guard counts.
- [x] Check [a generic matcher](../tests/programs/policy-generic.alu)
  with an unknown prefix. Run `cargo test --locked policy_generic` for
  alias sharing, empty prefixes and incorrect trait bounds.
- [x] Resolve `needs Publish<T>` through [two helpers](../tests/programs/policy-effect.alu).
  Run `cargo test --locked policy_effect` for handler choice, overlapping
  requirements and edits to aliases.
- [x] Check [policy refinements](../tests/programs/policy-refinement.alu)
  on arguments, locals and results. Run `cargo test --locked policy_refinement`
  for wrong guards, changed prefixes and compile-time literal checks.
- [x] Apply [a policy bound to an effect](../tests/programs/policy-operation.alu).
  Run `cargo test --locked policy_operation` for handler contracts and
  reuse of the returned view at a second request.
- [x] Check [directory and filename bytes](../tests/programs/scoped-paths.alu)
  with `cargo test --locked scoped_paths`. Compare 6,372 cases against
  a Rust matcher and reject a write before the last use of the name.
- [x] Support [consuming cleanup calls](../tests/programs/failed-close.alu).
  Run `cargo test --locked failed_close` for simulated descriptor reuse,
  combined errors and rejection of a second close.
- [x] Transfer [an owning struct](../tests/programs/acquire.alu) through
  a fallible acquisition. Run `cargo test --locked acquisition` for
  cleanup on both outcomes, borrowed matches and allocator identity.
- [x] Carry [a returned owner](../tests/programs/pending-close.alu) in
  a cleanup error. Run `cargo test --locked pending_close` for retries,
  propagation, stale views and shared or exclusive error borrows.
- [x] Schedule an [infallible consuming method](../tests/programs/deferred-owner.alu)
  with `defer` or `errdefer`. Run `cargo test --locked deferred_owner`
  for four allocation failures, two write failures and competing moves.
- [x] Reject a [read-only catch that consumes a cleanup owner](../tests/programs/pending-close-catch.alu).
  Run `cargo test --locked pending_close` for the same call with an ordinary error.
- [x] Match [scalar unions](../tests/programs/scalar-union.alu)
  outside errors. Run `cargo test --locked scalar_union` for all 961
  source and destination pairs, edits and native layout checks.
- [x] Prove progress in [a scanner and a countdown](../tests/programs/loop-progress.alu).
  Run `cargo test --locked loop_progress` for conditional steps, resets,
  overflow, a stalled branch and erasure of the counter snapshots.
- [x] Substitute [two allocator identities](../tests/programs/effect-transfer.alu)
  through nested effect aliases. Run `cargo test --locked effect_transfer`
  for swapped arguments, duplicate permissions and failure on each allocator.
- [x] Preserve a [field lifetime](../tests/programs/window-value.alu)
  when moving a struct into a callback. Run `cargo test --locked window_value`
  for ambiguous results, invalidated inputs and cleanup of an owned field.
- [x] [Exchange storage](../tests/programs/storage-swap.alu) under
  scheduled releases. Run `cargo test --locked storage_swap` for release
  order, six failure paths and stale views into either side.
- [x] Pass a [mutable buffer and allocator](../tests/programs/callback-storage.alu)
  directly to a callback. Run `cargo test --locked callback_storage` for
  forwarded permissions, 324 argument combinations and failed growth.
- [x] [Transfer storage](../tests/programs/callback-owner.alu) through
  callback arguments and results. Run `cargo test --locked callback_owner`
  for release counts after failed writes and allocation failures.
- [x] Report [duplicate names](../tests/programs/resolution-duplicates.alu)
  and [signature errors](../tests/programs/resolution-errors.alu) in source
  order. Run `cargo test --locked resolution_diagnostics` for clean and
  cached edits across five commands.
- [x] [Capture disjoint slices](../tests/programs/handler-slices.alu)
  in one handler. Run `cargo test --locked handler_slices` for 200 range
  combinations and five native comparisons with sanitizers.
- [x] [Choose a byte reference](../tests/programs/byte-choice.alu)
  with `if` or `match`. Run `cargo test --locked byte_choice` for conflicting
  writes, branch-local escapes and both native choices.
- [x] Prove disjoint borrows using a [saved count](../tests/programs/guarded-snapshot.alu)
  after an early exit, a completed loop or `?`. Run `cargo test --locked guarded_snapshot`
  for reassignment, repeated execution and clean versus cached edits.
- [x] [Borrow an append handle](../tests/programs/append-handle.alu)
  from the host. Run `cargo test --locked scoped_io_` for policy edits,
  standalone denial, raw output and failures on either append.
- [x] [Infer file policies](../tests/programs/append-scopes.alu)
  through generic helpers and handlers. Run `cargo test --locked generic_scopes`
  for repeated parameters, swapped declaration order and two host writers.
- [x] [Forward a writer](../tests/programs/callback-files.alu) through
  two helpers. Run `cargo test --locked callback_files` for swapped arguments
  and permissions on either file.
- [x] [Open and close](../tests/programs/open-append.alu) a guest-owned file
  through a host table of preopened files. Run `cargo test --locked scoped_io_open`
  for path edits, leaks, separate permissions and all five outcomes.
- [x] [Return a file](../tests/programs/open-generic.alu) under the directory
  policy through direct calls and [callbacks](../tests/programs/open-callback.alu).
  Run `cargo test --locked generic_directory` for two policies, failed
  operations, mixed arguments and edited patterns.
- [x] [Bind one directory grant](../tests/programs/grant-pair.alu) across
  sibling opens, moves, handlers and [callbacks](../tests/programs/grant-callback.alu).
  Run `cargo test --locked grant_identity` for mixed grants, escaping
  owners and generated code with and without a grant parameter.
- [x] [Carry a checked name](../tests/programs/checked-open.alu) through
  two helpers and reopen it. Run `cargo test --locked checked_open`
  for matcher counts, host denial on the second open, changed policies
  and a refill while the file remains open.
- [x] Count the [guarded read](../tests/programs/guarded-byte.alu) in
  generated C. Compare grep at two Clang optimization levels. Reject
  a hidden output call on a dead branch with an empty and a warm cache.
  Run `cargo test --locked -- checked_offsets tooling_defaults native_grep_matches`.
- [x] [Group alias errors](adr/0057-contract-diagnostics.md#alias-errors)
  within type resolution and effect expansion. Run
  `cargo test --locked resolution_diagnostics` for cycles, bad fields,
  broken uses and repairs.
- [x] [Reuse arithmetic proofs](adr/0038-cache-lifetime.md#edits-that-preserve-a-proof)
  across source shifts and unrelated declarations. Run
  `cargo test --locked -- disk_cache_ignores_function checked_open_line_shifts`
  for edits to a bound, a call and a directory guard.
- [x] Check [file owners at permanent handoffs](adr/0046-never.md#files-at-a-handoff).
  Run `cargo test --locked handoff` for transfer, local close, failure
  and direct abort in both engines.
- [x] [Reuse numeric borrow proofs](research/refinement-borrows.md#reusing-numeric-borrow-proofs).
  Run `cargo test --locked -- disk_cache_reuses_only disk_cache_distinguishes_derived guarded_snapshot`
  for edits to a guard, a derived offset and a snapshot.
- [x] Distinguish [two exits with the same code](adr/0049-typed-raise.md#two-exits-with-the-same-code).
  Run `cargo test --locked -- info_exits panic_and_raise` for both catch
  orders, forwarding and reuse of a caught code.
- [x] Pass a [disjoint sibling slice](../tests/programs/handler-sibling.alu)
  to a helper during a capture. Run `cargo test --locked handler_sibling`
  for both orders, overlap, nested installation and parent access.
- [x] [Compare direct and Salsa move checking](research/incremental-compilation.md#move-checking-on-real-functions)
  on lowered programs. Run `cargo test --locked incremental_moves`
  for edits to a transfer, both source locations and the declaration.
- [x] Allow [copies in call arguments](adr/0013-moves-and-copies.md#copies-in-call-arguments),
  typed bindings and returns. Run `cargo test --locked copy_argument`
  for a moved value, an owner and a shared view.
- [x] [Split nested structs](adr/0021-typed-remainders.md#nested-structs)
  containing move-only values, shared views and refinements. Run
  `cargo test --locked nested_struct` for copies, splits and stale views.
- [x] [Transfer nested storage](adr/0014-explicit-cleanup.md#nested-storage)
  through a remainder. Run `cargo test --locked nested_owner` for two
  allocator identities, leaks, allocation failures and failed writes.
- [x] [Preserve an owned struct](adr/0018-finish.md#returning-a-struct-after-failed-cleanup)
  in `FinishError.Cleanup`. Run `cargo test --locked finish_record` for
  all four outcomes and `python3 docs/research/pilot/owned_errors.py`
  for both native layouts.
- [x] [Check fixed-width counters](adr/0041-indexing-and-arithmetic.md#fixed-width-counters)
  in structs, results and unions. Run `cargo test --locked fixed_width`
  for overflow, limits and mixing widths.
- [x] [Check and wrap at the operand width](adr/0041-indexing-and-arithmetic.md#checked-and-wrapping-addition).
  Run `cargo test --locked fixed_add` for 98 comparisons with Rust and
  for a removed `?`.
- [x] [Preserve binary64 values](adr/0017-union-types.md#keeping-a-float-through-a-match)
  through widening, `?` and failed cleanup. Run `cargo test --locked float_union`
  and `python3 docs/research/pilot/float_union.py` for the precision comparison.
- [x] [Measure three union widths](adr/0017-union-types.md#representation-experiment).
  Run `python3 docs/research/pilot/scalar_unions.py` and
  `cargo test --locked scalar_union_width` for widening and narrowing.
- [x] [Check subtraction assignments](adr/0041-indexing-and-arithmetic.md#subtraction-assignments)
  in loops, fields, borrows and handlers. Run `cargo test --locked subtract_assign`
  for underflow and cancelled progress.
- [x] [Interrupt a proof write](adr/0038-cache-lifetime.md#interrupted-writes-and-branch-switches).
  Run `cargo build --locked --release` and `python3 docs/research/pilot/cache_interrupt.py`
  for a read-only cache, branch switches and 12 comparisons with clean commands.
- [x] [Preserve a parse offset](adr/0017-union-types.md#preserving-a-parse-offset)
  through a widening `?`. Run `cargo test --locked scalar_error` for the
  skipped output and a missing error member.
- [x] [Return a union inside Ok](adr/0017-union-types.md#a-union-inside-ok).
  Run `cargo test --locked union_result` for widening, errors and `mapErr`.
- [x] [Keep union members in pairs and catches](adr/0009-recoverable-errors.md#keeping-union-members-in-pairs-and-catches).
  Run `cargo test --locked union_result_nested` for both error layouts.
- [x] [Preserve union work values](adr/0018-finish.md#returning-a-union-after-failed-cleanup)
  through failed cleanup. Run `cargo test --locked finish_union` for all ten paths.
- [x] [Match a named group of errors](adr/0020-pattern-matching.md#matching-a-group-of-errors).
  Run `cargo test --locked error_group` for partial coverage, a borrowed
  error and payload preservation across a narrower return type.
- [x] [Carry unions of leaf failures through finish](adr/0018-finish.md#several-possible-failures-on-each-side).
  Run `cargo test --locked finish_error_unions` for all 16 combinations.
- [x] [Separate operation and branch locations](adr/0059-compiler-data.md#finding-the-current-source-range).
  Run `cargo test --locked source_sites` and the [comparison](research/compiler-data.md#source-ranges-in-the-lowered-graph)
  for current ranges after edits and identical compiler output.
- [x] [Select a scalar field by reference](adr/0053-conditional-borrows.md#selecting-a-scalar-field)
  with `if` or `match`. Run `cargo test --locked selected_field` for
  permissions, branch lifetimes, stale bounds and writes to refined fields.
- [x] [Prove progress across scalar mutual tail calls](adr/0045-termination.md#mutual-tail-calls).
  Run `cargo test --locked mutual_tail` and the [stack comparison](research/termination.md#mutual-tail-calls).
- [x] [Keep known inputs across branches](adr/0044-pure-functions.md#inputs-after-a-branch).
  Run `cargo test --locked joined_bound` for arithmetic, lengths, a changed
  back edge, a handler write and the absence of a runtime helper.
- [x] [Use declared unsigned widths in borrow conditions](adr/0054-borrow-conditions.md#unsigned-guard-widths).
  Run `cargo test --locked guard_width` and `cargo test --locked disk_cache`
  for 144 comparisons, widening edits and reuse after a byte write changes.
- [x] [Return named slices and forward pairs](adr/0056-slice-results.md#returning-named-slices).
  Run `cargo test --locked slice_results` for 200 range pairs, duplicate
  loans, escapes and declared lengths across three calls.
- [x] [Keep scalar error payloads in both causes](adr/0018-finish.md#keeping-a-payload-in-each-cause).
  Run `cargo test --locked nested_cause` for 25 combinations and
  [compare the two layouts](research/error-layout.md#nested-scalar-causes).
- [x] [Use braced match arms](adr/0020-pattern-matching.md#braced-arms).
  Run `cargo test --locked match_block` for parsing, scope, type
  agreement and cleanup on fallthrough, return, break and propagation.
- [x] [Match a bound error directly](adr/0020-pattern-matching.md#matching-a-bound-error).
  Run `cargo test --locked match_cause` for variant coverage,
  borrowed causes and use after move.
- [x] [Select one or more success types](adr/0020-pattern-matching.md#selecting-a-success-by-type).
  Run `cargo test --locked ok_member` for tag collisions, narrowing
  and coverage after edits to aliases and match arms.
- [x] [Require explicit transfers of bound errors](adr/0013-moves-and-copies.md#forwarding-a-bound-error).
  Run `cargo test --locked error_move` for field construction,
  forwarding, inspection after move and both control effects.
- [x] [Borrow an opened file](adr/0020-pattern-matching.md#borrowing-an-opened-file).
  Run `cargo test --locked file_borrow` for direct writes, handlers,
  access permissions and close counts on each failure path.
- [x] [Keep file policies and grants across nested structs](adr/0030-generic-scopes.md#files-in-generic-structs).
  Run `cargo test --locked file_record` for ownership through splits,
  callbacks, mismatched policies, missing closes and failure paths.
- [x] [Check conditional initializers](adr/0016-typed-blocks.md#conditional-initializers).
  Run `cargo test --locked typed_initializer` for both arms, nested
  attempts, type errors and cleanup on failed writes.
- [x] [Keep a file on the cleanup error path](adr/0018-finish.md#keeping-a-file-after-another-operation-fails).
  Run `cargo test --locked finish_file` to check the original grant,
  both causes, append permissions and the close obligation.
- [x] [Require a host-issued capability](adr/0035-library-policies.md#host-issued-capabilities)
  alongside the effect and the checked key. Run `cargo test --locked host_capability`
  for two destinations, local handling and refused requests.
- [x] [Check effects on trait methods](adr/0006-traits-and-effects.md#effects-on-trait-methods).
  Run `cargo test --locked trait_effect` for direct and generic calls,
  reordered handlers, failed writes and edits to effects.
- [x] [Handle exits through a trait method](adr/0049-typed-raise.md#exits-through-a-trait-method).
  Run `cargo test --locked trait_exit` for markers, catches, handler
  permissions and identical errors that take different exits.
- [x] [Check public and private functions across files](adr/0007-explicit-effects.md#public-functions-across-files).
  Run `cargo test --locked source_import` for direct imports, callbacks,
  refinements, dead writes, file removal and same-size edits.
- [x] [Index imported files once per command](research/incremental-compilation.md#repeated-imports-of-the-same-file).
  Run `python3 docs/research/pilot/imports.py` with release compilers
  and `cargo test --locked source_import` for links and cycles.
- [x] [Protect a retry handle's fields across files](adr/0019-cleanup-ownership.md#private-fields-on-retry-handles) under ADRs 0019,
  0021 and 0022. Allow the caller to move the handle into retry.
  Reject access to its storage. Run `cargo test --locked private_field`.
- [x] [Return a scalar on success](adr/0019-cleanup-ownership.md#returning-a-count-on-success) and a retry handle on failure under
  ADRs 0009, 0019 and 0020. Preserve ownership across `?` when
  the caller changes the success type. Run `cargo test --locked recovery_value`.
- [x] [Transfer both error fields together](adr/0019-cleanup-ownership.md#transferring-both-error-fields) under ADRs 0013,
  0019 and 0020. Reject implicit copies, repeated splits and lost
  tickets. Run `cargo test --locked recovery_pair`.
- [x] [Pass an owning cleanup error through `finish`](adr/0018-finish.md#returning-a-retry-handle) under ADRs 0018
  and 0019. Recover the handle on cleanup failure and double failure.
  Run `cargo test --locked finish_recovery`.
- [x] [Check slice results across imports](adr/0056-slice-results.md#imported-slice-results) under ADRs 0007, 0037 and
  0056. Keep the parent borrow until the last derived use. Compare
  clean and cached checks after editing the library body or removing
  a length promise. Run `cargo test --locked slice_results_import`.
- [x] [Compare combined target queries with symbolic proofs](research/pilot-baseline.md#checking-fixed-arrays-without-loops) for fixed
  arrays under ADR 0061. Check valid programs and require identical
  diagnostics for invalid operations. Run `cargo test --locked` and
  `python3 docs/research/pilot/target_proofs.py` with release compilers.
- [x] [Measure cross-file source discovery](research/pilot-baseline.md#finding-and-editing-code-across-imports) under ADR 0008. Give two
  independent readers the same three edits without file names.
  Replay first attempts with `python3 docs/research/pilot/import_edits.py`.
- [x] [Resolve callback identities inside cleanup errors](adr/0027-allocator-identity.md#callbacks-with-a-retry-handle)
  under ADRs 0018, 0019, 0027 and 0050. Run
  `cargo test --locked finish_recovery_callback`.
- [x] [Infer the allocator for inline scalar successes](adr/0027-allocator-identity.md#inline-successes) under ADRs 0019
  and 0027. Test a later allocator argument and a callback with a
  different parameter order. Run `cargo test --locked inline_recovery`.
- [x] [Return two owners after fallible acquisitions](adr/0051-error-cleanup.md#following-both-owners-through-a-call)
  under ADRs 0014, 0018, 0020, 0027 and 0051. Test release order on
  failure and transfer through `finish` on success or a failed close.
  Run `cargo test --locked buffer_pair`.
- [x] [Match a pair inside Ok](adr/0020-pattern-matching.md#matching-a-pair-inside-ok)
  under ADR 0020. Check moves, both borrow modes, wildcards and
  coverage. Run `cargo test --locked pair_pattern`.
- [x] [Check named releases for buffers, strings and owning results](adr/0052-defer.md#releasing-the-result-of-a-build)
  under ADRs 0014, 0027, 0051 and 0052. Count releases on success
  and each error. Run `cargo test --locked named_release`.
- [x] [Check pair reborrows](adr/0020-pattern-matching.md#reborrowing-a-pair)
  under ADRs 0012 and 0020. Preserve the reference permission and
  compare typed and inferred bindings with `cargo test --locked pair_reborrow`.
- [x] [Prove progress across mutual tail calls](adr/0045-termination.md#passing-a-counter-unchanged)
  under ADR 0045. Check every subcycle and the generated return
  statement after a C label. Run `cargo test --locked mutual_tail`
  and [the graph enumeration](research/termination.md#decreasing-once-per-cycle).
- [x] [Resolve inline errors for storage results](adr/0027-allocator-identity.md#inline-errors)
  under ADRs 0009 and 0027. Check evaluation order and reject an
  unknown identity with `cargo test --locked inline_failure`.
- [x] [Infer the allocator from a moved retry handle](adr/0019-cleanup-ownership.md#passing-the-retry-handle-directly)
  under ADRs 0019 and 0027. Test both forms of transfer and a
  conflicting argument with `cargo test --locked inline_retry`.
- [x] [Share proofs across names for one view](adr/0034-general-refinements.md#immutable-names-for-one-view)
  under ADRs 0012, 0034 and 0060. Check both guard directions in
  `lower.rs` and reject invalidated views and different inputs.
  Run `cargo test --locked -- predicate_alias polonius_matches`.
- [x] [Check repeated literals](adr/0034-general-refinements.md#repeated-literals) under ADRs 0034 and 0037. With bounded
  evaluation in `interpret.rs`, charge once per distinct predicate and
  byte sequence in each caller. Preserve each diagnostic and recheck
  edited helpers. Run `cargo test --locked literal_predicates`.
- [x] [Verify explicit discard](adr/0010-discard.md#discarding-a-count-or-an-error) under ADR 0010 after ADRs 0009 and
  0014. Check `adr_0010_discard.rs` against storage pairs and retry
  errors. Count calls and distinguish a discarded error from a
  discarded success with `cargo test --locked explicit_discard`.
- [x] [Match named I/O errors](adr/0020-pattern-matching.md#named-io-failures) under ADRs 0009 and 0020. Reuse the
  constructor names in `adr_0020_pattern_matching.rs` and compare
  typed and wildcard arms with host errors in the native backend.
  Run `cargo test --locked io_variant`.
- [x] [Prove nonincreasing transfers](adr/0045-termination.md#computing-a-counter) under ADRs 0045 and 0061 after
  direct counter forwarding. Check expressions in `adr_0061_constraint_checking.rs`
  and reject every cycle without a strict decrease in `adr_0045_termination.rs`.
  Run `cargo test --locked mutual_tail` and [the graph comparison](research/termination.md#computed-arguments).
- [x] [Relate repeated length guards](adr/0054-borrow-conditions.md#repeated-length-guards) under ADR 0054 after loan
  selection in ADR 0053. In `adr_0054_borrow_conditions.rs` recognize
  the same immutable view through a loop. Keep distinct views and
  fresh buffer reads independent. Run `cargo test --locked length_guard`.
- [x] [Use parameter contracts in borrow checks](adr/0054-borrow-conditions.md#parameter-contracts) under ADRs 0043 and
  0054. Reuse plain comparisons from the signature in
  `adr_0054_borrow_conditions.rs` and keep every alternative in a
  disjunction. Run `cargo test --locked borrow_contract` to check
  edits that weaken the promise or violate it at the call.
- [x] [Preserve byte predicates across length annotations](adr/0057-contract-diagnostics.md#a-prefix-with-a-checked-length) under
  ADRs 0034, 0043 and 0057. In `lower.rs` check a length without
  copying the view. Reject stale aliases, a false promise and uses
  that rely on a weakened result. Run `cargo test --locked prefix_contract`.
- [x] [Check unreachable calls in mixed forwarding cycles](research/termination.md#reachability-before-cycle-detection) after
  computed transfers under ADRs 0045 and 0061. In `adr_0045_termination.rs`
  and `adr_0061_constraint_checking.rs` require the same result for
  `n` and `n - 0` behind an impossible guard. Run
  `cargo test --locked mutual_tail` and compare the graph timings.
- [x] [Keep the length of a view selected before a loop](adr/0054-borrow-conditions.md#length-after-a-choice) under ADRs
  0053 and 0054. In `adr_0054_borrow_conditions.rs` preserve one
  stable length for the selection without equating it to either
  input. Run `cargo test --locked length_guard`.
- [x] [Check every literal reaching a directory open](adr/0033-checked-paths.md#names-selected-by-a-branch) after branch
  joins under ADRs 0029, 0033, 0034 and 0057. In
  `adr_0034_general_refinements.rs` keep unchecked dynamic input and
  literals in either arm order. Report each invalid name once per
  open and keep runtime checks for unchecked input. Run
  `cargo test --locked path_choice` and `cargo test --locked checked_open`.
- [x] [Use numeric helper promises in parameter bounds](adr/0054-borrow-conditions.md#helpers-in-parameter-bounds) during borrow
  checking under ADRs 0044, 0054 and 0061. After expanding the
  bounds in `adr_0044_pure_functions.rs`, prove that a prefix ends
  before a write in `adr_0054_borrow_conditions.rs`. Reject a weaker
  promise after a warm edit. Run `cargo test --locked borrow_contract`.
- [x] [Support shared references to owned buffer and string fields](adr/0053-conditional-borrows.md#selecting-a-shared-buffer-or-string-field)
  selected by `if` and `match` under ADRs 0023, 0053 and 0060. After
  scalar field selection, lower the read in `lower/records.rs` and
  preserve loans through `adr_0060_loan_analysis.rs`. Accept clearing
  the other field. Reject clearing the selected field before a
  derived view's last read. Run `cargo test --locked selected_storage`.
- [x] [Prove loop progress when either counter can grow](research/termination.md#repeated-counter-states)
  under ADRs 0045 and 0061. After the tuple proof in
  `adr_0061_constraint_checking.rs`, rule out repeated counter states.
  Reject a two-step cycle. Compare with the sum proof on 64 variants.
  Run `cargo test --locked loop_progress`.
- [x] [Reduce repeated solver queries for loops](research/termination.md#grouping-loop-checks) under ADRs 0045 and 0061.
  In `adr_0061_constraint_checking.rs` compare combined and individual
  queries after the ordered comparison fails. Preserve cycle rejection,
  arithmetic diagnostics and timeouts. Run `cargo test --locked loop_progress`
  and `python3 docs/research/pilot/loop_measures.py target/debug/alunan`.
- [x] [Keep fixed guard operands](adr/0045-termination.md#keeping-a-fixed-target) in counter repetition proofs under
  ADRs 0045 and 0061. In `adr_0045_termination.rs` recognize equality
  guards and preserve the target while a counter approaches it from
  either side. Reject a step that cycles. Run
  `cargo test --locked loop_progress`.

- [x] [Reuse proofs of nonincreasing mutual tail calls](adr/0038-cache-lifetime.md#mutual-tail-calls) under ADRs
  0038, 0045 and 0061. After classifying calls in
  `adr_0061_constraint_checking.rs`, save the result in
  `adr_0038_cache_lifetime.rs`. Rebuild the cycle check from current
  call sites. Compare warm and clean diagnostics after another function
  changes. Run `cargo test --locked mutual_tail`.

- [x] [Keep both owners](adr/0018-finish.md#recovering-two-owners) when `finish` returns a buffer and a retry
  handle under ADRs 0014, 0018, 0019 and 0027. Extend scalar recovery
  in `adr_0018_finish`, `lower/matching.rs`, `interpret.rs` and
  `adr_0039_native_backend`. Require both releases after propagation,
  preserve the allocator and inject failures at each allocation.
  Run `cargo test --locked finish_recovery`.

- [x] [Return a buffer on success and the original resource on failure](adr/0019-cleanup-ownership.md#returning-storage-or-the-original-owner)
  under ADRs 0019 and 0027. Reuse storage recovery in
  `adr_0043_refinement_aliases.rs` and `adr_0039_native_backend`.
  Preserve the resource through a change in success type at `?`.
  Reject dropping either alternative and verify one release per
  successful allocation. Run `cargo test --locked recovery_storage`.

- [x] [Infer allocator identities for inline `FinishError` arguments](adr/0027-allocator-identity.md#inline-cleanup-failures)
  under ADRs 0018, 0019 and 0027. After typed retry pairs, extend
  `lower/errors.rs` and `lower.rs`. Check the work owner against the
  ticket and later arguments. Preserve evaluation order and reject a
  false match between two functions' allocator slots. Run
  `cargo test --locked inline_finish`.

- [x] [Diagnose a wrapped owner passed to a bare record parameter](adr/0057-contract-diagnostics.md#passing-a-wrapped-record)
  under ADRs 0027 and 0057. In `adr_0027_allocator_identity.rs`
  distinguish the parameter type from its allocator before looking up
  caller names. Reorder the callee parameters and compare diagnostics
  across commands. Run `cargo test --locked allocator_parameter`.

- [x] [Preserve the allocator identity of a selected storage field](adr/0053-conditional-borrows.md#fields-from-different-allocators)
  under ADRs 0027 and 0053. In `lower/records.rs` instantiate the
  field type before joining branches. Reject selecting references to
  different allocators in either branch order. Accept selecting byte
  views after projecting each field. Run `cargo test --locked selected_storage`.

- [x] [Select an exclusive storage field with `if` or `match`](adr/0053-conditional-borrows.md#selecting-a-mutable-storage-field) under
  ADRs 0023, 0053 and 0060. After checking both field types in
  `lower/records.rs`, carry the selected address in `interpret.rs`
  and the native backend. Check direct writes and derived views
  in `adr_0060_loan_analysis.rs`. Accept clearing the selected
  field through `p.*`. Reject changing it before a view's last read.
  Run `cargo test --locked selected_storage`.

- [x] [Append through a selected storage field](adr/0053-conditional-borrows.md#appending-through-the-selected-address)
  under ADRs 0026, 0027, 0053 and 0060. Check the allocator before
  growth in `lower/buffers.rs`. Allow writes within capacity without
  an allocator. Keep the destination live through the append in
  `adr_0060_loan_analysis.rs`. Reject borrowing it as the source.
  Check returned views against both declared fields. Compare both
  engines on allocation failure and verify release order.
  Run `cargo test --locked selected_storage`.

### Verification rules

Read the rows in order. Prerequisites identify the subset needed to
start each item. For example, byte literals can ship before UTF-8 views
acquire return lifetimes. Finish the pilot first, then close the remaining
contracts in the same order. Search [main.rs](../src/main.rs) for each
module. An inline module holds only the design. Commands marked **future**
name tests still to write. A test filter that selects zero tests proves
nothing. Update the row when a test lands.

### Pilot and toolchain

| ADR | Status and gap | Requires | Rust module | Acceptance criteria | Verification |
| --- | --- | --- | --- | --- | --- |
| [0008](adr/0008-source-readability.md) | Principle. Two readers passed three local edits each. Two more passed three edits each across imports. | none | `adr_0008_source_readability` | Trace an allocation to its caller. Record searches, declarations followed, edit accuracy and remaining runtime dependencies for each design. | `rg -n -e Alloc -e appendGrowing -e pending examples/grep.alu` |
| [0032](adr/0032-compile-time-enforcement.md) | Principle. Count proofs and grant bindings leave no extra slots or C declarations. | none | `adr_0032_compile_time_enforcement`, `adr_0039_native_backend` | Compare native layouts and instructions with plain equivalents. Validate unchanged data once across two helpers. Reject stale facts and recheck host access on each open. | `cargo test --locked static_erasure` and `cargo test --locked grant_identity` |
| [0062](adr/0062-parser-architecture.md) | Partial. Typed and inferred bindings accept conditionals. Match arms accept blocks. | none | [`adr_0062_parser_architecture`](../src/adr_0062_parser_architecture/mod.rs) | Parse the unchanged pilot. Preserve byte offsets and the next declaration after damaged statements. Reject syntax errors before execution. Distinguish a tail value from a discarded statement. | `cargo test --locked adr_0062_parser_architecture` and `cargo test --locked typed_initializer` |
| [0059](adr/0059-compiler-data.md) | Partial. Typed arenas include a source table for instructions and exits. [Path checks and cleanup errors](research/compiler-data.md#file-policies-and-instruction-size) use declaration indices. Loan facts and declarations still carry ranges. | 0062 | [`adr_0059_compiler_data`](../src/adr_0059_compiler_data.rs) | Keep loan and refinement facts outside the graph. Reject a read reached from the wrong guard edge. Reuse unchanged checks after line shifts and render current spans. | `cargo test --locked reject_unsafe_edits_to_the_real_loop` and `cargo test --locked -- checked_open_line_shifts source_sites` |
| [0036](adr/0036-compiler-architecture.md) | Partial. Both engines consume the graph shown by `dump-ir`. Field loans are checked before erasure. | 0059, 0062 | [`adr_0036_compiler_architecture`](../src/adr_0036_compiler_architecture/mod.rs) | Dump source locations for generated edges. On split-line write failure run one release. Reject skipped cleanup and clearing a buffer before the last read. | `cargo test --locked adr_0036` and `cargo test --locked graph_cleanup` |
| [0001](adr/0001-typed-effects.md) | Partial. Named handlers declare escaping control effects. Callback effect parameters work. No closures or generic callback values. | 0036, 0062 | [`adr_0001_typed_effects`](../src/adr_0001_typed_effects/mod.rs) | Forward to the nearest handler. Infer callback effects at each call and reject a printer where a counter is legal. | `cargo test --locked adr_0001`, `cargo test --locked callback_effects` and `cargo test --locked handler_exits` and `cargo test --locked host_capability` |
| [0007](adr/0007-explicit-effects.md) | Verified for public and private functions, trait methods and callbacks. [Imported functions](../src/adr_0007_explicit_effects/sources.rs) require a direct import. | 0001 | [`adr_0007_explicit_effects`](../src/adr_0007_explicit_effects.rs) | Reject hidden writes in public and private helpers and at callback calls, including unreachable paths. | `cargo test --locked require_effect_at_the_request`, `cargo test --locked callback_effects`, `cargo test --locked handler_exits` and `cargo test --locked source_import` |
| [0009](adr/0009-recoverable-errors.md) | Partial. Scalar, union, nested scalar and owned buffer results propagate to functions and attempts. Pairs and nested results retain scalar unions. `mapErr` accepts a constructor with one error payload. | 0036 | [`adr_0009_recoverable_errors`](../src/adr_0009_recoverable_errors.rs) | Preserve errors through `?`. Require explicit `mapErr` for enum wrapping. Verify one write after propagation and two when retaining both results. | `cargo test --locked propagation_skips`, `cargo test --locked result_pairs` and `cargo test --locked -- map_err union_result_nested`, `cargo test --locked inline_failure` |
| [0013](adr/0013-moves-and-copies.md) | Partial. Arrays and structs copy explicitly. Buffers and bound errors require explicit moves. Copy rejects owning and move-only fields, including nested structs. | 0036 | [`adr_0013_moves_and_copies`](../src/adr_0013_moves_and_copies.rs) | Require moves at bindings, calls and returns. Reject reuse. Check explicit array copies, Copy fields and exclusive references. | `cargo test --locked a_release_consumes` and `cargo test --locked -- aggregate_moves error_move`, `cargo test --locked nominal_structs`, `cargo test --locked copy_argument`, `cargo test --locked record_fields`, `cargo test --locked owned_remainder` |
| [0014](adr/0014-explicit-cleanup.md) | Partial. Tracks buffers through calls, callbacks, returns, Ok, FinishError.Cleanup and nested splits. Append files require close or transfer, including inside FinishError.Cleanup. Aggregates containing files remain open. | 0009, 0013 | [`adr_0014_explicit_cleanup`](../src/adr_0014_explicit_cleanup.rs) | Track obligations through structs and errors. Reject leaks and duplicate releases on every recoverable exit. Count one cleanup after a failed scan. | `cargo test --locked adr_0014`, `cargo test --locked consuming_calls` and `cargo test --locked result_transfer`, `cargo test --locked owned_remainder`, `cargo test --locked nested_owner`, `cargo test --locked callback_owner` and `cargo test --locked grant_identity` and `cargo test --locked finish_file` |
| [0012](adr/0012-ownership.md) | Partial. Local views survive calls. Ambiguous byte results require explicit dependencies. | 0036 | [`adr_0012_ownership`](../src/adr_0012_ownership.rs) | Reject a refill while a hit remains live. Allow unrelated pattern changes and reuse after the last read. Require a declared source for ambiguous results. | `cargo test --locked shared_arguments` and `cargo test --locked view_last_use` |
| [0061](adr/0061-constraint-checking.md) | Partial. Z3 checks arithmetic and read bounds with a [solver work budget](adr/0177-proof-work.md) per function. Acyclic graphs use target bounds first. | 0059 | [`adr_0061_constraint_checking`](../src/adr_0061_constraint_checking.rs) | Solve graph and Boolean cases first. Share unresolved proofs across loans, bounds and termination. Reject the weakened matcher bound and report exhausted function budgets as inconclusive. | `cargo test --locked reject_unsafe_edits_to_the_real_loop` and `cargo test --locked adr_0061_constraint_checking` |
| [0041](adr/0041-indexing-and-arithmetic.md) | Verified for byte reads, slices, unsigned offset arithmetic, `+=` and `-=`. | 0036, 0061 | [`adr_0041_indexing_and_arithmetic`](../src/adr_0041_indexing_and_arithmetic.rs) | Reject unsafe intermediate sums and reversed slices. Accept empty end slices. Distinguish overflow from out-of-range access and verify no duplicate guard in C. | `cargo test --locked reject_unsafe_edits`, `cargo test --locked checked_offsets`, `cargo test --locked fixed_width` and `cargo test --locked -- fixed_add subtract_assign` |
| [0025](adr/0025-bytes-and-text.md) | Prototype verified for borrowed text, checked slicing and exact byte search. | 0041 | [`adr_0025_bytes_and_text`](../src/adr_0025_bytes_and_text.rs) | Preserve split and invalid bytes. Report invalid and incomplete offsets. Reject text indexing and mutation under a live view. Check slice boundaries without allocating. | `cargo test --locked adr_0025`, `cargo test --locked utf8_views` and `cargo test --locked text_search` |
| [0017](adr/0017-union-types.md) | Partial. Nested aliases flatten and deduplicate error or scalar members. All eight scalars can appear in unions or error variants. Unions with owners or views remain open. | 0036, 0062 | [`adr_0017_union_types`](../src/adr_0017_union_types.rs) | Flatten aliases, merge duplicates and preserve payloads on widening. Reject narrowing and implicit branch unions. Support ordinary values. | `cargo test --locked check_and_run_reject_an_unprotected` and `cargo test --locked -- union_members scalar_union float_union scalar_error union_result ok_member` |
| [0020](adr/0020-pattern-matching.md) | Partial. Braced arms can release a buffer or transfer control. Bound errors and named I/O variants match directly. Typed arms select individual or grouped scalar successes. Result matches can lend storage or a file before transferring ownership. Scalar reads copy. Borrowed errors cannot transfer. A pair of scalar results or storage owners can move into two bindings. Two-field errors support moves and inspection. Struct splits can borrow named fields or move a remainder. Pairs allow shared and exclusive borrows, including inside Ok. Borrowed remainders keep each field live through its last use. | 0013, 0017 | [`adr_0020_pattern_matching`](../src/adr_0020_pattern_matching.rs) | Check nested cases and union coverage. Bind moved, shared and exclusive inputs correctly. Reject a wildcard that abandons an owner. | `cargo test --locked adr_0020`, `cargo test --locked -- enum_error io_variant error_group match_cause match_block ok_member file_borrow`, `cargo test --locked match_ownership`, `cargo test --locked map_err`, `cargo test --locked typed_remainders`, `cargo test --locked borrowed_patterns`, `cargo test --locked borrowed_pairs` and `cargo test --locked borrowed_remainders`, `cargo test --locked buffer_pair`, `cargo test --locked pair_pattern`, `cargo test --locked pair_reborrow` |
| [0045](adr/0045-termination.md) | Partial. Loops can prove progress by excluding repeated counter states. Scalar tail calls use ordered unsigned counters. Mutual tail calls can compute nonincreasing tuples between strict decreases. They require matching scalar signatures. Non-tail recursion still fails. | 0007, 0036, 0061 | [`adr_0045_termination`](../src/adr_0045_termination.rs) | Prove countdown recursion. Reject a repeated state even with Stall. Distinguish timeout from a cycle. Propagate Stall through callbacks and handlers and exclude it from predicates. | `cargo test --locked require_both_host_permissions`, `cargo test --locked termination_cycles`, `cargo test --locked countdown`, `cargo test --locked loop_progress` and `cargo test --locked mutual_tail` |
| [0034](adr/0034-general-refinements.md) | Partial. Numeric bounds and unary byte predicates work on guarded views, immutable aliases, literals and returned views. [Counted copies](adr/0286-assembled-paths.md) can prove a path assembled from checked components. General contracts remain open. | 0036, 0045, 0061 | [`adr_0034_general_refinements`](../src/adr_0034_general_refinements.rs) | Verify pure predicates. Accept guarded arguments and typed bindings after one validation. Reject missing, stale or branch-local facts. Distinguish invalid inputs from an exhausted proof budget. | `cargo test --locked the_read_bound_is_checked`, `cargo test --locked predicate_guards`, `cargo test --locked literal_predicates`, `cargo test --locked returned_predicates` and `cargo test --locked assembled_path` |
| [0004](adr/0004-allocation.md) | Partial. Both engines handle failed growth through callbacks and handlers. Fixed arenas reuse storage on reset. | 0001, 0014 | [`adr_0004_allocation`](../src/adr_0004_allocation.rs) | Count zero requests within capacity. Preserve bytes on failure. Charge helpers, handlers and callbacks to the correct allocator in both engines. | `cargo test --locked adr_0004` and `cargo test --locked sanitized_native_failures` |
| [0027](adr/0027-allocator-identity.md) | Partial. Captured allocators, owning struct fields and named field permissions retain identity. Local scopes use fresh identities. Callbacks can borrow, consume and return storage. | 0004, 0012, 0014 | [`adr_0027_allocator_identity`](../src/adr_0027_allocator_identity.rs) | Give each scope a fresh identity. Reject cross-arena growth, release, early reset and escape through errors or callbacks. Charge local requests to the caller. | `cargo test --locked helper_substitution_connects`, `cargo test --locked owned_remainder`, `cargo test --locked field_growth`, `cargo test --locked arena_`, `cargo test --locked callback_storage`, `cargo test --locked callback_owner`, `cargo test --locked finish_recovery_callback`, `cargo test --locked inline_recovery`, `cargo test --locked buffer_pair`, `cargo test --locked inline_failure`, `cargo test --locked inline_finish`, `cargo test --locked inline_retry` |
| [0028](adr/0028-resource-effects.md) | Prototype verified for allocation, release and reset on fixed storage. | 0027 | [`adr_0028_resource_effects`](../src/adr_0028_resource_effects.rs) | Allow release alone. Require both effects for replacement. Check captured releases through callbacks. Reset once on read failure and reject reset inside a live scope. | `cargo test --locked growth_requires_an_explicit`, `cargo test --locked arena_` |
| [0052](adr/0052-defer.md) | Partial. Named releases can consume buffers, strings, structs, storage pairs and owning results. Swaps preserve the scheduled release. [A record release](adr/0287-deferred-record-release.md) can take two allocator handles when both parameters are live. | 0013, 0014, 0028 | [`adr_0052_defer`](../src/adr_0052_defer.rs) | Check reverse order on fallthrough, return, `?`, loop exit, panic and raise. Skip abort. Reject a competing move or a returned view into freed storage. | `cargo test --locked deferred_releases_run_in_reverse_order`, `cargo test --locked deferred_owner`, `cargo test --locked storage_swap`, `cargo test --locked named_release` and `cargo test --locked deferred_parcel` |
| [0063](adr/0063-stateful-handlers.md) | A handler and its caller can write disjoint sibling slices. Both must be bound before installation. | 0001, 0012 | [`adr_0063_stateful_handlers`](../src/adr_0063_stateful_handlers/mod.rs) | Keep captures exclusive through argument evaluation. Preserve writes across errors, permit nested reborrows, forget stale bounds and reject overflow at 8192 bytes plus a newline. | `cargo test --locked adr_0063_stateful_handlers`, `cargo test --locked handler_slices` and `cargo test --locked handler_sibling` |
| [0064](adr/0064-streaming-input.md) | Commands choose their input loop in Alunan. | 0034, 0045, 0063 | [`adr_0064_streaming_input`](../src/adr_0064_streaming_input/mod.rs) | Run once per stream. Check the count against the named destination. Retry interruption, reject impossible counts, preserve split lines and stop after failed reads or writes. | `cargo test --locked adr_0064_streaming_input` |
| [0060](adr/0060-loan-analysis.md) | Partial. Verified for byte views, alias reads and whole writes on the common subset. Alunan handles path conditions and byte ranges. | 0012, 0059 | [`adr_0060_loan_analysis`](../src/adr_0060_loan_analysis.rs) | Track origins across derived views, joins, back edges and error exits. Mark borrow, conflict and last use. Compare loan and access with Polonius. Measure both engines on clean and edited functions. | `cargo test --locked adr_0060_loan_analysis` and [release timings](research/polonius.md) |
| [0053](adr/0053-conditional-borrows.md) | Partial. Boolean guards narrow views, subslices and named field loans. Fresh byte and scalar field references retain guards through if and match. Shared and mutable references preserve the selected buffer or string loan through the last read of a derived view. | 0060 | [`adr_0053_conditional_borrows`](../src/adr_0053_conditional_borrows.rs) | Accept grep's joined view. Reject an early clear through a derived view. Distinguish the same immutable Boolean from another binding or iteration in both `if` and `match`. | `cargo test --locked adr_0053_conditional_borrows` and `cargo test --locked -- byte_choice selected_field`, `cargo test --locked selected_storage` |
| [0000](adr/0000-first-compiler.md) | Partial. Both engines pass the pilot in a fresh clone. | 0020, 0025, 0034, 0053, 0064 | [`adr_0000_first_compiler`](../src/adr_0000_first_compiler.rs) | Run unchanged grep from a clean checkout in both engines. Compare bytes, diagnostics, status and failure cleanup with docs/grep.md. | `cargo test --locked --test cli` and `cargo test --locked grep_pilot` |
| [0039](adr/0039-native-backend.md) | Prototype verified on arm64 macOS. C11 handles command launch and borrowed handler state. | 0000, 0036 | [`adr_0039_native_backend`](../src/adr_0039_native_backend/mod.rs) | Emit source-mapped C11 from checked blocks in evaluation order. Compare pilot bytes, errors, status, requests and releases with interpretation under Clang and sanitizers. Measure build time and size. | `cargo test --locked --test native_grep` |
| [0058](adr/0058-tooling-defaults.md) | Verified for single files and imported functions. Both Clang optimization levels pass the pilot. | 0036, 0039 | [`adr_0058_tooling_defaults`](../src/adr_0058_tooling_defaults.rs) | Reject a hidden write before check, run or build can succeed. Compare diagnostics after cache deletion and a line shift. Compare native behavior at -O0 and -O2. | `cargo test --locked -- tooling_defaults native_grep_matches incremental_edits` |
| [0040](adr/0040-compiler-distribution.md) | Partial. [Local archive](../scripts/build-macos.sh) verified on one Mac. | 0039 | [`adr_0040_compiler_distribution`](../src/adr_0040_compiler_distribution.rs) | Package compiler and library for arm64 macOS. Check and interpret without developer tools. Trace Clang and SDK versions via xcrun. Diagnose missing tools. Run the standalone executable on a clean Mac. | `cargo test --locked --test distribution`, `scripts/build-macos.sh` and clean Mac run |

### Remaining accepted contracts

| ADR | Status and gap | Requires | Rust module | Acceptance criteria | Verification |
| --- | --- | --- | --- | --- | --- |
| [0005](adr/0005-suspension.md) | Signatures constrain calls, trait methods, callbacks and handlers. Native connection tasks can suspend on I/O. [Vim](adr/0284-suspension-sites.md) marks possible suspension in saved standalone files. | 0001, 0007 | [`adr_0005_suspension`](../src/adr_0005_suspension.rs) | Reject a suspending helper, callback or handler under a non-suspending signature. Accept a blocking reader. | `cargo test --locked suspension_effects`, `cargo test --locked callback_effects` and [the compiler and Vim checks](adr/0284-suspension-sites.md#checks) |
| [0006](adr/0006-traits-and-effects.md) | Shared methods check effects on calls and implementations. A parameterized effect accepts one type or policy. General bounds remain open. | 0001, 0036 | [`adr_0006_traits_and_effects`](../src/adr_0006_traits_and_effects.rs) | Dispatch a matcher by type and an emitter by handler. Distinguish missing trait implementations from wrong effect arguments. | `cargo test --locked matcher_and_emit`, `cargo test --locked policy_effect`, `cargo test --locked trait_effect` and `cargo test --locked host_capability` |
| [0010](adr/0010-discard.md) | Verified for current types, including owner pairs and retry errors. | 0009, 0014 | [`adr_0010_discard`](../src/adr_0010_discard.rs) | Reject unused non-unit results and discarded owners. Evaluate `discard` once and propagate only when `?` is present. | `cargo test --locked -- explicit_discard propagation_skips owned_results` and [the program corpus](research/pilot/corpus.py) |
| [0011](adr/0011-memory-safety.md) | Partial. [Ownership checks](ownership-correctness.md) cover escaping views, resets and duplicate releases. [Scoped worker loans](adr/0279-partition-worker-loan.md) exclude concurrent parent access, including when [the caller selects the boundaries](adr/0285-worker-cuts.md). The finite proof covers a subset of the graph. | 0012, 0014, 0041 | `adr_0011_memory_safety`, `adr_0060_loan_analysis` | Reject dangling views, invalidating resets, uninitialized reads, races and duplicate releases. Run valid native cases under sanitizers without a collector. | `cargo test --locked --bin alunan -- reject_unsafe_edits ownership_model_rejects_mixed_pools view_last_use_cannot_escape freed_twice` and `cargo test --locked --test packages -- worker_slices partition_on_workers task_output` |
| [0016](adr/0016-typed-blocks.md) | Partial. Typed blocks, conditional initializers and nested attempts handle Result. Forwarded panic and typed raises cross attempts. | 0009, 0014, 0017 | [`adr_0016_typed_blocks`](../src/adr_0016_typed_blocks.rs) | Send `?` to the nearest typed attempt. Keep return function-wide. Reject bare success, omitted result types and incompatible inner errors. | `cargo test --locked nested_attempts` and `cargo test --locked info_exits` and `cargo test --locked typed_initializer` |
| [0018](adr/0018-finish.md) | Partial. Work and cleanup failures can carry scalar unions. Cleanup preserves an opened file or a struct containing files. A scalar, buffer or string can accompany a retry handle. A pair of storage owners can pass through Cleanup. Separate allocator identities remain open. | 0014, 0020 | [adr_0018_finish](../src/adr_0018_finish/mod.rs) | Test all four work and cleanup outcomes. Keep same-type errors ordered and preserve the owner after successful work and failed cleanup. | `cargo test --locked work_count`, `cargo test --locked paired_errors`, `cargo test --locked finish_outcomes`, `cargo test --locked finish_owned` and `cargo test --locked -- finish_record finish_union finish_error_unions nested_cause` and `cargo test --locked finish_file`, `cargo test --locked finish_recovery`, `cargo test --locked buffer_pair` |
| [0021](adr/0021-typed-remainders.md) | Partial. Splits preserve field visibility, scalar and view fields, [two direct storage owners](adr/0216-record-allocators.md) with separate allocators or [two direct files](adr/0283-record-grants.md) with separate grants. Nested structs can hold storage, views and refined values. Storage pairs share one allocator. Mixed file and buffer pairs remain open. | 0014, 0020 | [`adr_0021_typed_remainders`](../src/adr_0021_typed_remainders.rs) | Split a struct twice. Reject unknown or removed fields, partial moves and implicit projection. Keep new owners in the remainder. | `cargo test --locked typed_remainders`, `cargo test --locked nested_struct`, `cargo test --locked nested_owner` and `cargo test --locked owned_remainder` and `cargo test --locked file_record`, `cargo test --locked private_field`, `cargo test --locked buffer_pair` |
| [0026](adr/0026-owned-strings.md) | Prototype verified for empty strings, concat, appends, views and release. | 0014, 0025, 0027, 0028 | [`adr_0026_owned_strings`](../src/adr_0026_owned_strings.rs) | Concatenate "grep: café" in one 11-byte request. Preserve text on full capacity and failed growth. Reject edits with a live view. Release once on write failure. | `cargo test --locked owned_strings` |
| [0037](adr/0037-incremental-compilation.md) | Partial. Traces show reuse of arithmetic and numeric borrow proofs. Salsa checks real move graphs in tests. Parsing and resolution still rerun. | 0036, 0059 | [`adr_0037_incremental_compilation`](../src/adr_0037_incremental_compilation.rs) | Trace per-function reuse. Match fresh checks, spans and execution after body, contract, name, predicate and budget edits. Reused callers must execute the new implementation. | `cargo test --locked incremental_edits` and `cargo test --locked incremental_moves` |
| [0042](adr/0042-reusable-indices.md) | Prototype verified. An ordinary Alunan helper returns the requested offset on success. | 0034, 0041 | [`adr_0042_reusable_indices`](../src/adr_0042_reusable_indices.rs) | Check the requested index once across ordered lengths. Reject substituted zero, unrelated lengths and reuse after a shorter refill. Emit a single integer. | `cargo test --locked reusable_indices` |
| [0043](adr/0043-refinement-aliases.md) | Prototype verified. Multiple same-width counter arguments, equality, comparisons, conjunctions and byte policies work. | 0034, 0041 | [`adr_0043_refinement_aliases`](../src/adr_0043_refinement_aliases.rs) | Resolve binders before substitution. Distinguish an 8192-byte count from index 8191. Preserve old limits across assignment. Compare inline and alias C and invalidate edited contracts. | `cargo test --locked refinement_aliases`, `cargo test --locked reusable_indices`, `cargo test --locked policy_refinement` |
| [0046](adr/0046-never.md) | Prototype verified. Permanent calls and event loops require transfer or release. | 0014, 0045 | [`adr_0046_never`](../src/adr_0046_never.rs) | Accept a nonreturning event loop. Reject fallthrough, reachable returns and a stalled inner scan. Require `Stall` on a wrapper that can also return. Reject a stranded buffer or file. Count closes before abort. | `cargo test --locked adr_0046_never` and `cargo test --locked handoff` |
| [0054](adr/0054-borrow-conditions.md) | Partial. Unsigned guards cover u8, u32, u64 and usize definitions outside cycles. Stable parameter bounds, numeric helper promises and view lengths survive loops. Loop-carried relationships remain conservative. | 0053, 0061 | [`adr_0054_borrow_conditions`](../src/adr_0054_borrow_conditions.rs) | Accept complementary and transitive guards. Reject equality overlap, a missing comparison, reassignment and exhausted proofs. Emit no extra native guard. | `cargo test --locked adr_0054_borrow_conditions`, `cargo test --locked guarded_view`, `cargo test --locked guarded_snapshot`, `cargo test --locked guard_width`, `cargo test --locked length_guard`, `cargo test --locked borrow_contract` |
| [0057](adr/0057-contract-diagnostics.md) | Partial. Report missing predicates, invalid path literals, unsafe arithmetic sites and independent body errors. Collect top-level name errors and errors across function and handler signatures. Type and effect aliases report independent failures within each phase. Later phases require valid prerequisites. | 0034, 0059 | [`adr_0057_contract_diagnostics`](../src/adr_0057_contract_diagnostics.rs) | Mark the return and declaration for a broken promise. Mark every failing caller for a weakened promise, including unused helpers. Distinguish unknown facts from proven violations. | `cargo test --locked both_commands_show_the_conflict`, `cargo test --locked -- contract_diagnostics prefix_contract`, `cargo test --locked resolution_diagnostics`, `cargo test --locked source_import` and `cargo test --locked path_choice` |
| [0019](adr/0019-cleanup-ownership.md) | Partial. Close can return a count, buffer or string on success and a private retry handle on failure. Append handles are consumed on either close outcome. A failed cleanup can return a retry handle through `finish`. | 0014, 0018 | [`adr_0019_cleanup_ownership`](../src/adr_0019_cleanup_ownership.rs) | Simulate descriptor reuse after close fails. Never retry a consumed file. Allow only operations on the returned owner and reject dropping a pending close. | `cargo test --locked failed_close`, `cargo test --locked acquisition`, `cargo test --locked pending_close`, `cargo test --locked scoped_io_open`, `cargo test --locked private_field`, `cargo test --locked recovery_value`, `cargo test --locked recovery_storage`, `cargo test --locked recovery_pair`, `cargo test --locked finish_recovery`, `cargo test --locked inline_retry` |
| [0022](adr/0022-receiver-fields.md) | Partial. Methods and free functions check per-field access. Named field borrows work within a function. | 0012, 0021 | [`adr_0022_receiver_fields`](../src/adr_0022_receiver_fields.rs) | Permit `hits` on a remainder with count. Reject missing fields, undeclared helper access and conflicts on the listed fields. | `cargo test --locked receiver_fields` and `cargo test --locked method_growth`, `cargo test --locked private_field` |
| [0035](adr/0035-library-policies.md) | Partial. Constructors check each field in source order. ID examples use usize and u64. Generic matchers read associated byte constants. Generic effects use the same policy. Refined topic aliases work. [Host-issued capabilities](../src/adr_0035_library_policies/capabilities.rs) support one operation on a refined byte key and a payload. Other host signatures remain open. | 0006, 0034 | [`adr_0035_library_policies`](../src/adr_0035_library_policies.rs) | Accept aliases and reject lookalike structs and zero IDs. Define path and topic policies in libraries. Require a separate issuer capability and effect for each operation. | `cargo test --locked nominal_structs` and `cargo test --locked library_policies`, `cargo test --locked fixed_width`, `cargo test --locked record_fields`, `cargo test --locked policy_constants`, `cargo test --locked policy_generic`, `cargo test --locked policy_operation` and `cargo test --locked host_capability` |
| [0038](adr/0038-cache-lifetime.md) | Verified for arithmetic and numeric borrow proofs and compile-time results. Loan discovery reruns. Import edits use the saved files on every command. | 0037 | [`adr_0038_cache_lifetime`](../src/adr_0038_cache_lifetime.rs) | Validate versioned entries per worktree. Compare clean results after branch switches, same-size edits, upgrades, concurrent or interrupted writes, deletion and read-only access. | `cargo test --locked disk_cache`, `python3 docs/research/pilot/cache_interrupt.py` and `cargo test --locked source_import` |
| [0044](adr/0044-pure-functions.md) | Prototype verified for numeric alias arguments. Concrete evaluation covers scalar code and equal inputs across branches and loop back edges. | 0043, 0045 | [`adr_0044_pure_functions`](../src/adr_0044_pure_functions.rs) | Verify both guards for a copy bounded by min. Weaken its contract and reject the indirect proof. Reject effectful, partial or cyclic helpers. Emit no type-only call. | `cargo test --locked pure_bounds` and `cargo test --locked -- literal_bounds joined_bound` |
| [0047](adr/0047-abort.md) | Prototype verified. Abort skips guest cleanup and native exit hooks. | 0007, 0046 | [`adr_0047_abort`](../src/adr_0047_abort.rs) | Reject hidden or handled `Abort`. End only the guest in the interpreter. Verify zero releases on abort in a native child and one on read failure. | `cargo test --locked abort` |
| [0048](adr/0048-panic-recovery.md) | Partial. Read-only calls, named callbacks and known handler chains support recovery. | 0001, 0014, 0046 | [`adr_0048_panic_recovery`](../src/adr_0048_panic_recovery.rs) | Catch a read-only validator panic once, preserve nested results and reject a lost owner or partial mutation. Compare native branches and size with explicit errors. | `cargo test --locked panic`, `cargo test --locked owned_results` |
| [0055](adr/0055-disjoint-borrows.md) | Partial. Direct mutable ranges, shared views and writes use original offsets. Named views and individual byte references work. Handlers can share disjoint slices with their callers. Direct access through the parent remains restricted. | 0041, 0054 | [`adr_0055_disjoint_borrows`](../src/adr_0055_disjoint_borrows.rs) | Prove separation in the original storage. Accept adjacent slices, distinct indices and empty views. Reject overlap, out-of-bounds endpoints and early reallocation. | `cargo test --locked adr_0055` and `cargo test --locked byte_reference` |
| [0023](adr/0023-mixed-field-borrows.md) | Partial. Scalar writes, mixed calls and storage updates work. Methods can grow fields on a remainder. | 0022 | [`adr_0023_mixed_field_borrows`](../src/adr_0023_mixed_field_borrows.rs) | Run all six held-borrow cases for methods and free functions. Distinguish direct field loans from borrowing the whole value first. | `cargo test --locked mixed_field_borrows`, `cargo test --locked field_storage` and `cargo test --locked field_writes` |
| [0029](adr/0029-scoped-io.md) | Borrowed and owned append handles work through nested records. Native commands use [managed directories](adr/0120-managed-directories.md) for lookup. A [two-level walk](adr/0189-directory-walk.md) requires separate list, inspect and descend grants. | 0018, 0019, 0035 | [`adr_0029_scoped_io`](../src/adr_0029_scoped_io.rs) | Require capabilities and effects after alias expansion. Reject alias cycles, invalid literals, symlinks, mount crossings and nonregular targets. Preserve existing bytes and both append and close errors. | `cargo test --locked effect_sets`, `cargo test --locked effect_transfer`, `cargo test --locked scoped_paths`, `cargo test --locked scoped_io_`, `cargo test --locked file_record` and `cargo test --locked --test packages -- managed_directory directory_walk interrupted_file_close` |
| [0049](adr/0049-typed-raise.md) | Partial. Exact catches on direct calls, inherent and trait methods, operations and named callbacks. `Panic` and `Raise<PanicInfo>` can share a signature. At most two result layers. | 0006, 0048 | [`adr_0049_typed_raise`](../src/adr_0049_typed_raise.rs) | Select the nearest catch with the exact error type. Distinguish returned and raised errors of the same type. Reject skipped frees through callbacks. | `cargo test --locked typed_raise`, `cargo test --locked info_exits`, `cargo test --locked method_exits`, `cargo test --locked owned_results` and `cargo test --locked trait_exit` |
| [0024](adr/0024-permission-aliases.md) | Partial. Byte results accept one or several sources. Slice pairs require one exclusive source. Mixed aliases accept field sources. Named inputs, stored lifetimes on methods and callback binders work. Borrowed structs accept lifetime arguments. Structs can combine stored lifetimes with an allocator identity. Moving a struct preserves the declared field sources. | 0022, 0023 | [`adr_0024_permission_aliases`](../src/adr_0024_permission_aliases.rs) | Expand aliases with fresh lifetimes. Keep only the declared sources live. Reject ambiguous results and let a window view outlive its wrapper. | `cargo test --locked result_lifetimes`, `cargo test --locked permission_aliases`, `cargo test --locked named_lifetimes`, `cargo test --locked stored_lifetimes`, `cargo test --locked window_parameters`, `cargo test --locked stored_allocator`, `cargo test --locked window_value` and `cargo test --locked callback_lifetimes` |
| [0030](adr/0030-generic-scopes.md) | Partial. Directory policies survive results, consuming calls, callbacks and handler borrows. Nested structs preserve a single file scope. [Two direct append files](adr/0283-record-grants.md) can use independent policies. | 0006, 0029 | [`adr_0030_generic_scopes`](../src/adr_0030_generic_scopes.rs) | Infer policy from handles through helpers, aliases, handlers and callbacks. Reject mixed scopes for one parameter even with identical rules. Accept independent parameters. | `cargo test --locked effect_transfer`, `cargo test --locked generic_scopes`, `cargo test --locked callback_files`, `cargo test --locked generic_directory` and `cargo test --locked file_record` |
| [0050](adr/0050-explicit-propagation.md) | Partial. Methods, open callbacks, operations and direct calls forward Panic and typed raises. Mixed calls require a catch. NoRaise bounds cover named callbacks. | 0009, 0016, 0049 | [`adr_0050_explicit_propagation`](../src/adr_0050_explicit_propagation.rs) | Require `?` for forwarded raises and panics, including open effects. Reject `mixed()?` and `mixed()??`. Catch first and propagate each result separately. | `cargo test --locked mixed_calls`, `cargo test --locked panic` and `cargo test --locked callback_bound` |
| [0051](adr/0051-error-cleanup.md) | Partial. Result errors, panics and typed raises run scheduled frees. Struct releases also run on propagated Result errors. Validation releases two buffers in reverse order. | 0016, 0049, 0052 | [`adr_0051_error_cleanup`](../src/adr_0051_error_cleanup.rs) | Release reached owners in reverse order on escaping errors, raises and panics. Preserve owners on local recovery or success. Reject fallible releases and double moves. | `cargo test --locked errdefer` , `cargo test --locked deferred_owner` and `cargo test --locked storage_swap`, `cargo test --locked buffer_pair`, `cargo test --locked named_release` |
| [0031](adr/0031-grant-identity.md) | Verified for append files, [two direct file grants](adr/0283-record-grants.md), single-scope nested structs, helper results, handlers and named callbacks. | 0027, 0030 | [`adr_0031_grant_identity`](../src/adr_0031_grant_identity.rs) | Preserve one grant through sibling opens and moves. Reject mixed grants, escaping handles and undeclared handler writes. Emit no grant field or comparison. | `cargo test --locked --bin alunan --test native_grep --test packages -- grant_identity generic_directory file_record record_grants` |
| [0056](adr/0056-slice-results.md) | Partial. Direct, named and forwarded slice pairs carry length promises across imports. Separate object compilation remains open. | 0024, 0043, 0055 | [`adr_0056_slice_results`](../src/adr_0056_slice_results.rs) | Check separation at each return. Keep the parent reserved through both last uses. Require a guard or length promise for indexing. Split `abcdef` at two into `ab` and `cdef`. | `cargo test --locked slice_results` |
| [0033](adr/0033-checked-paths.md) | Verified for direct byte matcher predicates and host callbacks. Equivalent user-defined algorithms still require a raw open. | 0031, 0034, 0035 | [`adr_0033_checked_paths`](../src/adr_0033_checked_paths.rs) | Keep facts specific to a policy and view. Count zero literal checks and one dynamic check for identical rules. Change one rule and require two checks. Enforce each host open. | `cargo test --locked checked_paths`, `cargo test --locked scoped_paths` and `cargo test --locked checked_open`. |

### Definition identity, compile-time calls and callback cleanup

| ADR | Status and gap | Requires | Rust module | Acceptance criteria | Verification |
| --- | --- | --- | --- | --- | --- |
| [0002](adr/0002-definition-identity.md) | Verified for the pilot and recursive groups. Addresses are local to the compiler build. Nominal records and callback parameters remain outside the prototype. | 0036 | [`adr_0002_definition_identity`](../src/adr_0002_definition_identity.rs) | Preserve addresses across renames, change transitive callers after a body edit and recover the same addresses on rebuild. Run both saved versions by address. | `cargo test --locked definition_addresses` |
| [0003](adr/0003-compile-time-evaluation.md) | Verified for effect-free named calls with literal inputs and Boolean or integer results. | 0002, 0007, 0036 | [`adr_0003_compile_time_evaluation`](../src/adr_0003_compile_time_evaluation.rs) | Compare embedded and runtime matches. Reject runtime inputs, effects and excess work. Invalidate results after helper edits. | `cargo test --locked comptime` |
| [0015](adr/0015-chained-cleanup.md) | Verified with ordinary callbacks and `defer`. The pending struct can only store a success flag for the work result. | 0001, 0012, 0014 | [`adr_0015_chained_cleanup`](../src/adr_0015_chained_cleanup.rs) | Compare three [two-buffer forms](../tests/programs/chained-cleanup.alu). Count one release per acquired buffer on every path. Reject escaping borrows and skipped releases. Preserve both errors on a failed read and close. | `cargo test --locked -- chained_cleanup failed_close` |

### Measurements and open questions

[The first pilot measurements](research/pilot-baseline.md) cover build
and execution time, peak runtime memory, artifact sizes and allocation
counts. Separate runs measure proof reuse and peak checker memory.
[The editing baseline](research/pilot-baseline.md#first-attempt-source-edits)
records the prompt, searches and six first attempts. Run
`python3 docs/research/pilot/edits.py` after a debug build.

For each baseline record the commit, machine, tool versions, flags,
input bytes and repetition count. Use the same literal search and byte
fixtures for Alunan, Rust, Go, Zig and system grep where supported.
Measure clean builds and single-body edits separately. Record wall time,
peak RSS, requests, bytes released, stripped binary size and compiler size.
Use `/usr/bin/time -l` on macOS and `wc -c` for artifact sizes.
For readability, give independent readers the same edits to a guard,
handler and release. Record searches, files visited and first-pass test
results. Keep targets separate from measurements.

The [loan checker comparison](research/polonius.md) uses the same
compiler graphs for Alunan and Polonius.
