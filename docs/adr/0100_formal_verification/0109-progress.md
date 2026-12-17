# 0109. Safety, liveness and fairness

Status: Proposed

[ADR 0144](../0144-progress.md) checks pending obligations under weak
fairness and replays repeating counterexamples in finite models.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Does the stream search eventually return?
Search `rg -n 'loop|Input.read|n == 0|Stall' examples/stream.alu`.
Follow the input handler. Each read can respect its length contract
while an infinite input keeps the outer loop alive.

## Decision

Keep four propositions separate. Safety excludes a bad prefix.
Reachability exhibits one path. Deadlock freedom requires a successor
at every nonterminal reachable state. Liveness requires eventual
satisfaction on all admitted runs. Classify waiting separately from
success. For infinite-trace semantics add a self-loop only to explicitly
terminal states and evaluate the property there too. Report nonterminal
deadlock before completing traces.

For the retry fixture ask whether every accepted payment eventually
reaches Paid or Exhausted. Define acceptance at first acquisition.
Require eventual provider processing, delivery or declared loss,
timeout and expiry when needed, eventual recovery and scheduling of
continuously enabled worker actions. Name each obligation by actor and
action. Weak fairness covers continuously enabled actions. Repeatedly
enabled actions may need strong fairness or a different protocol.
Use the [temporal checker](https://github.com/verse-lab/veil/blob/main/docs/TemporalChecker-Guide.md)
only for supported formulas. Unsupported assumptions block the claim.

Check that an admitted run reaches acceptance and a fair continuation
exists. Require a successful payment witness separately. Eventual Paid
alone needs stronger premises than a fixed attempt budget with failures.
For a progress proof across levels, map fair concrete runs to fair
abstract runs. Supply a decreasing well-founded rank for invisible
segments or prove another reason they cannot continue forever while an
obligation is pending. Safety simulation alone permits starvation.

## Acceptance

Allow a scheduler to postpone a ready worker indefinitely and show the
repeating cycle. Restore only the needed fairness premises. Disable
provider progress and require a waiting counterexample. An infinite
local retry loop must fail progress even when no charge is duplicated.
