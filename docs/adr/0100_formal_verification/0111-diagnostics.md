# 0111. Verification results and trace replay

Status: Proposed

[ADR 0140](../0140-required-lean-proofs.md) covers
the dependency-free Lean subset on macOS. Proof runs start clean.
[ADR 0141](../0141-finite-models.md) adds finite Veil jobs and model
replay. [ADR 0142](../0142-stream-replay.md) replays one concrete
WebSocket connection. [ADR 0143](../0143-stream-interruptions.md)
adds interrupted transfers and checks declared replays before launch.
[ADR 0148](../0148-tcp-transition-coverage.md) adds paths for every
reachable TCP model transition. General provider replay and evidence
reuse remain open.

[ADR 0144](../0144-progress.md) checks pending obligations under weak
fairness and replays repeating counterexamples in finite models.

[ADR 0146](../0146-evidence-graphs.md) adds the evidence view for
checked Lean declarations and finite model instances.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Which write failed when two reports share a source site?
Search `rg -n 'report\(|Output.line' examples/stream.alu`.
Follow the call stack and current chunk. A line number alone loses the
dynamic occurrence and cannot drive replay.

## Decision

Propose these commands. Resolve names in the selected package.

| Command | Contract |
| --- | --- |
| `alunan verify` | Run all declared checks and report each claim. |
| `alunan verify extract NAME` | Materialize the selected IR and Lean definitions without claiming success of a proof. |
| `alunan verify prove NAME` | Check one theorem and its dependencies. |
| `alunan verify explore NAME` | Run the selected model instance. |
| `alunan verify explain NAME` | Show subject, proposition, assumptions, coverage and current evidence. |
| `alunan verify replay TRACE` | Reproduce choices in a controlled interpreter. |
| `alunan verify graph NAME --level LEVEL` | Render a [view](0112-views.md) from recorded evidence. |

Return zero only for a completed requested task. Return one for a
violated claim or failed proof, two for unavailable evidence, invalid
configuration or tool failure. For suites use the highest applicable
code and retain every outcome. A failed tactic does not prove a bug.

Emit versioned JSON alongside human output. Version 1 requires claim
ID, subject and digest, property and digest, dependencies, target,
tool identities, assumptions, bounds, evidence kind, outcome and sites.
Evidence kinds are kernel, solver, finite, bounded and replay. Outcomes
are established, violated, open, unknown, unsupported and error.
Use open for undischarged goals, unknown for limits. Require completion
and counts for finite success. Include checked depth for bounded success.
For kernel results include audited axioms. Reject incompatible versions,
missing evidence and impossible combinations such as an established
kernel theorem with unfinished goals.

## Replay

Record initial state, actor, action, occurrence, input, scheduling choice,
environment outcome, projected events and source origin per transition.
Keep a cycle index for temporal traces. Bind the trace to the exact
model, instance, source map and program. Reject stale identities. Keep
sensitive payloads local. A redacted trace without replay inputs can
still explain a finding but cannot certify reproduction.

First replay in the model. Then use mapped actions to constrain concrete
execution with simulated providers. Never issue real host writes.
Search hidden choices up to a recorded bound. Compare each projected
event and final violation. A matching run is a concrete witness under
that environment. An impossible abstract step requires an explanation
or proof of impossibility. Exhausting a search budget is inconclusive.
Replay a temporal cycle only when the repeated state and fairness
conditions match. A long finite wait alone cannot refute liveness.

## Acceptance

Reproduce the duplicate-charge mutation, report both occurrences and
the lost acknowledgement. Change the program and reject the stale
trace. Supply an abstract trace with a reply before its request and
identify the first unmatched action. Keep the original model finding.
