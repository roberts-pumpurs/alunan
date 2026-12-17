# 0110. Verification packages and invalidation

Status: Proposed

[ADR 0140](../0140-required-lean-proofs.md) covers
the dependency-free Lean subset on macOS. Proof runs start clean.
[ADR 0141](../0141-finite-models.md) adds finite Veil jobs and model
replay. [ADR 0143](../0143-stream-interruptions.md) checks declared TCP
replays. [ADR 0146](../0146-evidence-graphs.md) traces dependencies
for a selected job. Evidence reuse remains open.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Can a cached proof survive a different handler?
Search `rg -n 'Terminal|BrokenPipe|handle report' examples/line.alu`.
Changing only the installation leaves report unchanged. Follow the
root to the selected handler before reusing a theorem about main.

## Decision

Extend [package manifests](../0068-packages.md) with named verification
targets. This proposed example assumes the line program is a binary
crate named line. The current standalone example has no such manifest.

```toml
[verify.report]
root = "line::report"
project = "verify/report"
spec = "Specification.reportContract"
proof = "Proof.reportCorrect"
kind = "lean"
```

Project is a package-relative Lake project. Resolve qualified Lean
names by module and final declaration. For lean require root, spec
and proof. For veil require project, model module, named check and
specification identifier. For example, the following target requests
a finite check whose instance lives in the Retry module.

```toml
[verify.retry]
kind = "veil"
project = "verify/retry"
model = "Retry"
check = "twoWorkers"
spec = "Retry.singleCharge"
```

Resolve check as a unique adapter registration in that module.
Reject a result for a different property, even in the same module.
Omit root for model-only work. A root on
a model records coverage intent only. Declare the refinement theorem
as a separate lean target. Keep finite instances and bounds in the
reviewed model. Reject unknown keys, duplicate names and empty suites
requested explicitly. A workspace checks selected members' declarations.
Dependencies cannot register executable proof jobs in a consumer.

Run declared targets in check, build and run after language checks,
before publishing a build or starting execution. Reuse valid evidence.
Undeclared experiments run separately through the pinned Lake project.
A package without targets needs no proof tools. A missing tool, unknown
result or stale declaration blocks a required target. No skip switch.
A focused command cannot establish that the package passed.

Treat Lake files, plugins, tactics and generators as build-time code.
Require explicit project trust before execution, including on editor
checks. Follow [build execution](../0090_rust_support/0098-build-execution.md)
for admission principles. Resolve dependencies during an explicit lock
update. Pin Lean, Lake, Veil, solver binaries and transitive packages by
revision and content in the verification section of alunan.lock, checking
the Lake manifest and lean-toolchain for agreement. Use isolated build
directories, declared inputs and no network during checking. If isolation
or complete input tracking is unavailable, disable reuse for that job.
Do not claim isolation merely because a directory is fresh.

## Cache protocol

Key a result by schema, compiler and extractor versions, semantics,
target widths, resolved root closure, installations, operation selectors,
environment, specification, proofs, imports, tools, relevant build
inputs and bounds. Hash canonical length-prefixed fields with SHA-256.
Recompute the set of writers and observers before consulting a prior
entry. A new caller outside a function claim affects a whole-application
claim if it reaches a covered resource. Invalidate conservatively when
aliasing is unclear. Remap diagnostics on source-only changes.

Publish verified results atomically after checking the exact inputs
again. Store failed traces for review separately. Reject partial,
foreign or untrusted cache entries. Never accept a cached PASS string
as proof. Start with clean runs until dependency tracking is tested.

## Acceptance

Change a transitive handler, a proof import, a target width and an
instance bound independently. Require new checks. Add an unrelated
comment and remap locations. Kill a job during publication and retry.
Compare cold and warm outcomes across check, build and run.
