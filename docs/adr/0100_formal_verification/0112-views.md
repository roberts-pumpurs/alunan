# 0112. Proof and state machine views

Status: Proposed

[ADR 0141](../0141-finite-models.md) implements finite protocol checks,
model replay and the protocol and trace views.

[ADR 0144](../0144-progress.md) checks pending obligations under weak
fairness and replays repeating counterexamples in finite models.

[ADR 0146](../0146-evidence-graphs.md) adds the evidence view for
checked Lean declarations and finite model instances.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Can an output error disappear when viewing search as a single action?
Search `rg -n 'report\(|Output.line|defer' examples/stream.alu`.
Trace the error through report and cleanup. An overview loses that
path if it groups all returns by function name.

## Decision

Keep two graphs. The behavior graph contains states and labeled steps.
The evidence graph contains propositions, definitions, proofs, models
and assumptions. Link them by stable claim, action and source identities.
Derive proof dependencies from elaborated declarations, including
transitive axioms. Distinguish specification dependencies from lemmas
used by a particular proof. Never infer execution order from proof order.

Use implementation for concrete steps and author-defined names such
as protocol and business for [abstractions](0105-refinement.md).
Each level declares observations, labels, projection and parent.
Reject cycles and ambiguous paths. Mark every edge as proved, conditional
or unlinked. A display grouping alone has no proof status. A relation
with several valid abstract states needs a recorded witness for a
specific trace or a display of all alternatives.

Render deterministic JSON and Mermaid locally. Escape labels and order
nodes by stable identity. Include the instance, scope, missing links,
assumptions and truncation in the view. Separate possible model paths
from witnessed runs. Preserve terminal distinctions, duplicate events
and the loop entry of a failing cycle. Collapse invisible steps only
with an expansion list. When projecting one counterexample, project
that actual sequence. Joining independently reachable edges can invent
a trace. Keep plain text search available without a renderer.

## Acceptance

Expand a second charge into both request sites and their worker epochs.
Collapse back to one payment without losing the two commits. Follow the
at-most-once theorem to its provider assumption. Remove the refinement
proof and require the view to show the gap. A renamed source label
changes presentation only.
