# Alunan delivery plan for Waves 7 through 11

The [roadmap](roadmap.md#general-purpose-language-milestones) tracks
delivery. These are planned changes. The [first six waves](general-purpose.md)
supply the applications, acceptance tests and initial measurements.
Keep the compiler in Rust. Self-hosting is out of scope.

## Scheduling and handoff

After Wave 6, freeze speculative language additions. A failing application,
a measured cost or a missing guarantee justifies reopening a decision.
Keep the smallest reproducer. Prefer removing a special case or fixing a
diagnostic before adding syntax. Apply the same mandatory checks to check,
build and run. Keep core-only defaults and explicit authority on every target.

The integration owner assigns each row below to an independent team.
Start work as soon as its input exists. A wave closes when its exit checks
pass on the combined revision. A later wave can start earlier.

| Start when | Independent assignments | Integration dependency |
| --- | --- | --- |
| Wave 6 publishes a reproducible baseline | W7 measurements, incremental checking, native build costs, first MLIR lowering | Agree on the checked graph and result format before changing caches or running backend comparisons. |
| Applications pass their release checks | W8 task authors, language audit, diagnostic review. W9 inventory and package resolution. W10 corpus and specification. | Freeze the ten task prompts and the baseline compiler before testing proposed repairs. |
| A package builds outside the checkout | W9 library maintainers migrate callers by package. W10 tests installation and upgrades. | One owner changes shared library lookup, provider identities and lock formats. |
| W7 can compile and measure one program through MLIR | W11 lowering, proof correspondence, target support and benchmarks | Use one revision for both backends. Promote targets individually after W10 checks pass. |

Use the [integration procedure](general-purpose.md#integrating-parallel-work).
Give each team a base commit, exclusive files, a real caller, a failure case
and a stopping condition. Report the tip, changed interfaces, commands,
results, measurements and unresolved assumptions. The integration owner
reruns affected checks together, links evidence in the roadmap and syncs
verified commits. Stop assigning variants once the stated check passes.
Record a blocked dependency by name and continue independent work.

## Wave 7. Make edits fast and start the MLIR comparison

Start with the [Wave 6 measurements](implementation.md#compiler-measurements).
Keep one benchmark driver for the lifetime of the migration. Its first
report can have C data alone. Add the paired MLIR run in the same change
that enables a workload. Mark unsupported cases explicitly.

### Build measurements

Use a release build of the compiler. Time the locked server build with
`alunan build --locked --bin server` in [the WebSocket package](../examples/websocket/README.md).
Measure package checking separately. Repeat on search, tasks, the client
and the issue service. Record a clean build of the Rust compiler and its
toolchain dependencies separately from time spent building Alunan programs.

| Server development workload on the reference machine | Proposed median budget |
| --- | ---: |
| Unchanged check | under 10 ms |
| Check after a private function edit | under 50 ms |
| Unchanged executable build | under 50 ms |
| Executable build after that edit | under 200 ms |
| Cold check | under 500 ms |
| Cold executable build | under 1 s |

These are targets for the interactive edit cycle. Publish the machine,
CPU allocation, OS, compiler revision, tool versions, flags, input hashes
and proof settings. A cold trial starts with empty Alunan caches and no
outputs. Specify the state of the filesystem cache. A warm trial reuses
a successful build in a fresh process. Alternate backend order on an idle
machine. Save individual samples, sample count, median, p95 and peak
memory. Repeat a baseline to estimate noise before enforcing a regression
limit. Keep development and optimized release results separate.

### Assignments

1. Instrument parsing, name resolution, type and loan checks, constraint
   solving, required proofs, specialization, lowering, optimization, object
   generation and linking. Report critical path, cache hits, work repeated
   and bytes written. Measure process startup and peak memory as package
   and function counts grow.
2. Use [incremental compilation](adr/0037-incremental-compilation.md) and
   [cache lifetime](adr/0038-cache-lifetime.md) to trace a private edit,
   an exported signature change and a changed proof dependency. Reuse
   unaffected results. Check target width, tool version, grants and provider
   changes. Compare diagnostics, proof outcomes and execution with a clean
   rebuild after each edit. A cached success must fail after a bad edit.
3. Measure skipped native work. Trace an unchanged build and a deleted
   executable. The former should issue no compiler or linker invocation.
   The latter must restore a usable binary. Try function-level reuse,
   parallel checking or parallel solver calls only where the trace shows
   a cost. Keep diagnostics deterministic and bound concurrent memory.
4. Pin an MLIR and LLVM toolchain and lower one checked byte loop through
   MLIR to LLVM and a linked object. Keep it selectable in the comparison
   driver. Run the [masking checks](roadmap.md#evaluate-mlir-on-the-websocket-masking-loop).
   Inspect the emitted instructions. Report scalar and vector results
   separately. Hand the lowering contract to Wave 11.

### Permanent runtime comparisons

| Workload | Compare on identical inputs | Check before counting throughput |
| --- | --- | --- |
| Search | [Pinned repository](general-purpose.md#literal-search-baseline), one and several workers, ripgrep | Same selected files, line bytes, ordering and status |
| HTTP and WebSocket | Independent slow and fast peers, concurrent connections, small and large messages | Recipients, payload, bounded buffering, shutdown and release |
| JSON, text and binary codecs | Valid, malformed and split inputs, including scalar tails | Decoded values, consumed bytes and failure positions |
| Store | Fixed transaction history with reads, writes and compaction | Identical durability settings and reopened state |
| Task graph | Wide and deep graphs with current, changed and failed inputs | Same runnable jobs, skips and cancellation behavior |

Pair optimized C and MLIR on the same target with equivalent flags.
Use Rust, Go, Zig or optimized C implementations as independent comparisons
where contracts match. Report throughput, latency distribution, CPU time,
allocations, peak memory and executable size. Keep kernel timings separate
from application results. Save commands, raw results and regressions with
the benchmark sources. Run short correctness cases on changes and repeat
the full comparison on a dedicated machine for releases.

**Exit check.** Reproduce the report from a clean checkout. Demonstrate
one real improvement against the baseline, verify the cache edit matrix
in [incremental tests](../tests/incremental.rs) and publish the first paired
MLIR result. For each missed budget, name the measured cost and the next
experiment or record why the target needs revision. Never report a miss
as a pass.

## Wave 8. Simplify the language and measure agent productivity

### Ten tasks

Use exactly ten tasks. Give a fresh agent the same behavior contract,
fixtures, documentation access and resource limits in each language.
Use equivalent starter projects and idiomatic build commands. Pin the
model, effort, toolchains and available libraries. Rotate the language
order. Keep evaluation tests private to the runner during each attempt.

| Task | Required result | Failure the evaluator checks |
| --- | --- | --- |
| 1. Search a tree | Return stable matching locations | Nested exclusions and an unreadable entry |
| 2. Fold records | Aggregate grouped byte counts | Empty input and duplicate keys |
| 3. Decode a stream | Emit complete length-prefixed records | Split header and truncated body |
| 4. Transform a document | Select typed JSON fields and emit CSV | Missing field, embedded quote and newline |
| 5. Schedule jobs | Run independent prerequisites concurrently | A failed prerequisite prevents launch |
| 6. Fetch a document | Stream a response within a deadline | A redirect cannot reach an unapproved origin |
| 7. Recover a store | Replay complete committed transactions | Ignore an interrupted final commit |
| 8. Broadcast an update | Notify two connected clients | One slow reader cannot stall the other |
| 9. Edit an issue | Save an authorized versioned change | Reject a stale edit without a notification |
| 10. Repair a resource leak | Preserve output and release each resource once | Failure acquiring the second resource |

One baseline round comprises 30 attempts across Alunan, Rust and Go.
Keep timeouts and failures in the denominator. Record first-build success,
compiler iterations, tokens, elapsed time to a correct solution, failed
hidden checks after apparent success and workarounds. Preserve the first
diagnostic and the edit that repaired it. Report each task separately.
Use the same ten tasks for subsequent rounds and label repeated attempts.
Ten tasks can identify specific problems. They cannot establish a general
language ranking.

### Language and diagnostics review

* Search the six waves for boilerplate, temporary copies and helper
  functions introduced to appease the compiler. Review inference, trait
  constraints, associated types, closure captures, iterators, pattern
  matching, error propagation, loans, formatting, visibility and
  compile-time expressions against these callers.
* List competing spellings and exceptions in the parser, checker,
  formatter and documentation. Choose one rule where callers can share
  it. Migrate the corpus, remove redundant handling and test rejected
  programs. Document any change in evaluation order or ownership before
  accepting it.
* For a failed loan, show where the owner came from, where the loan
  began, its last use and the conflicting operation. For an open proof,
  show the missing fact and source sites. Compare terminal, editor and
  [JSON output](adr/0700-check-diagnostics.md). Use advisory lints for
  repeated mistakes. Preserve mandatory errors in all commands.

**Exit check.** Publish the ten-task results, rank observed problems by
failed tasks and repair cost, and rerun after the fixes. Show at least
one simpler real caller or removed special case and one diagnostic that
helps repair a failed task. Require the original negative tests to keep
failing for the right reason. Record remaining proposals separately.

## Wave 9. Keep the base small and ship external packages

The base contains only language primitives. Keep the standard library
smaller than Rust's. Require a language-level reason for every built-in.
If an ordinary package can express a facility, ship it as a package.
First-party maintenance does not give a package implicit imports,
allocator access or host authority.

1. **Inventory.** Trace [core lookup](../src/adr_0070_core_by_default.rs),
   [library sources](../src/library), [providers](../src/adr_0071_host_environments)
   and [package resolution](../src/adr_0068_packages.rs). For each public
   item record its callers, compiler dependency, authority and destination.
   Start with scalar and control semantics, borrows, slices, effects and
   the types required by language constructs. Justify each exception in
   a decision that revisits [ADR 0070](adr/0070-core-by-default.md).
   Count public modules, declarations and implicit dependencies before
   and after. Compare the same categories against a pinned Rust release.
2. **Extraction.** Move one pure facility such as Base64 first. Build it
   as an ordinary locked dependency outside the compiler checkout. Then
   move an allocating collection and a host-facing helper. Keep compiler
   support for intrinsic operations and provider admission narrowly
   specified. Test the missing package, missing allocator and missing
   grant independently. Migrate callers before deleting old lookup paths.
3. **Package coverage.** Assign independent maintainers for collections
   and algorithms, text and regex, dates and time zones, files and
   processes, networking and TLS, codecs and serialization, concurrency,
   testing, logging and metrics. Reuse working libraries. Prioritize a
   missing package only when an application needs it. Each package needs
   documentation, tests, supported targets and a list of required effects.
4. **Distribution.** Extend [vendoring](adr/0217-vendored-sources.md)
   with versioned package identities, discovery, publishing, review and
   offline restoration. Test in a local index before enabling a public
   service. Resolve two versions, pin transitive inputs, relocate the
   checkout and rebuild offline. Reject a changed archive, an unexpected
   source and a missing lock entry. Show the dependency and authority
   changes before an upgrade.

**Exit check.** Publish the reviewed base inventory and prevent unreviewed
additions in CI. A clean core-only program must build without a registry,
heap, filesystem or network imports. Install an external application with
locked packages and run it offline. Recheck the first six waves after migration.
Report package size separately from what a minimal binary links.

## Wave 10. Define the language and harden releases

* Write one versioned language reference. Cover grammar, types, inference,
  evaluation order, arithmetic, ownership, errors, effects, capabilities,
  progress, cleanup, concurrency and modules. Link each rule to executable
  positive and negative cases and the decision that explains it. Mark
  experimental features and target differences. Give readers a short
  path to their first checked package.
* Build a conformance suite from real programs. Generate valid and
  malformed source for the parser and checker. Minimize crashes, hangs
  and engine disagreements. Compare results, diagnostics, visible effects
  and cleanup on every supported engine. Track bounds and trusted steps
  for [Lean](../tests/lean.py) and [Rust bridge](../tests/rust-proof.py)
  claims. Keep counterexamples that change behavior with the same status.
* Exercise resource limits, cancellation, allocation failure, interrupted
  storage, slow consumers and repeated startup and shutdown. Check native
  memory use with sanitizers. Debug a failing optimized binary and resolve
  the call back to the original Alunan file and line.
* Install release archives on clean machines. Publish a support matrix
  for macOS arm64, Linux arm64 and x86-64, both WASI profiles and board
  targets. Identify hardware, emulation and compile-only checks. Test
  upgrading a previous package, lock, diagnostics consumer and editor.
  Specify versioning, deprecation, migration and rollback rules.

**Exit check.** A second checkout can reproduce the release checklist
from the published instructions. Every stable rule has a conformance
case. Resolve known wrong-code, authority, ownership and data-loss
failures in the supported set before release. List remaining limits and
the tests that establish them.

## Wave 11. Switch supported targets to MLIR

[MLIR](adr/1308-alunan-mlir.md) is the default on arm64 macOS and Thumb.
The macOS preview ships only this build path. Linux and WASI still use
C in source builds. The broader 1.0 promotion criteria below remain open.
Keep the interpreter and C backend as comparison tools during migration.
The [original experiment](adr/0254-mlir-backend.md) supplies a first
workload. A single loop cannot decide the backend strategy.

1. Specify the conversion of the [checked graph](adr/0036-compiler-architecture.md)
   to MLIR. Preserve source locations, signedness, bounds, alias facts,
   effect order, grants, cancellation and cleanup. Use standard dialects
   where their rules fit. Give Alunan-specific operations verifiers and
   explicit conditions for lowering. Reject illegal transformations.
2. Lower scalar control flow, calls, arrays, slices and records first.
   Follow with allocation, errors, host calls, Rust bridges, suspension
   and workers. Lower through the LLVM dialect to LLVM IR, objects and
   linked programs. Track supported operations and target ABIs. Make an
   unsupported case visible. Never count a C fallback as an MLIR result.
3. Compare each new workload with the interpreter where supported and
   with the [C backend](adr/0039-native-backend.md). Run Wave 7 benchmarks
   in the same change. Check schedules, recipients and release traces.
   Relate the checked program to lowering decisions in Lean. Mutate a
   bound, effect order and release edge. Record what the verifier checks
   and what still relies on LLVM, the ABI and the host.
4. Produce a target report covering conformance, source-level debugging,
   toolchain distribution, build and link cost, runtime, memory and
   binary size. Compare to the fastest correct C baseline on the same
   revision. Investigate regressions above measured noise. Fix them or
   document a reviewed tradeoff before promotion. Exercise a rollback.

**Exit check.** Switch the default separately for each supported target
after its report passes. Publish remaining gaps for targets still on C.
Retire production paths only after their callers migrate and the release
suite passes without fallback. Keep a reproducible reference revision
for future comparisons. No compiler bootstrap is required.

## Alunan 1.0 release decision

Publish a release candidate with the supported language subset, minimal
base inventory, package compatibility policy, MLIR target reports, ten-task
results, benchmark data and known limitations. Verify installation,
documentation examples, an offline upgrade and the reference applications
from a clean workspace. Link each claim to the exact tested revision.
Resolve release blockers before tagging. Keep experimental facilities out
of the stability promise.
