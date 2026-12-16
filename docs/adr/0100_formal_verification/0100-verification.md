# 0100. Formal verification and trust

Status: Proposed

The [matcher proof](../0137-matcher-totality.md) connects a reference
model to checked IR. The tests reject a weaker theorem about a
constant-false matcher.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Can a matcher that always returns false pass the compiler?
Search `rg -n 'fn matches|return false' examples/line.alu` and follow
`report` to see why a missed match suppresses output. The
[tooling defaults](../0058-tooling-defaults.md) explicitly allow this
implementation to type check. Only an independent specification tells
us which lines should match.

## Decision

Keep [ordinary refinements](../0034-general-refinements.md) automatic.
A project can declare additional verification targets in a
[package](0110-packages.md). Keep specifications and proof scripts
outside production source. No proof changes a type, supplies a grant,
discharges a required language check or changes generated code.

Give each claim a named subject, proposition, quantifiers, observations,
assumptions, evidence and source dependencies. Record these distinctions
independently. A single green result loses information.

| Subject | What a successful check establishes | What the reviewer must still inspect |
| --- | --- | --- |
| Abstract model | A property under the model's rules | Whether it describes the intended business promise |
| Extracted program | A property of selected checked definitions | Compiler lowering, erasure, extraction and primitive semantics |
| Refinement | The stated relation between two specific subjects | Observation coverage and assumptions about the environment |
| Executable | No such proof in this series | Backend, runtime, linker, external services and deployment |

Compose evidence only through a checked theorem connecting the actual
subjects. For safety, combine trace inclusion with the property over
all included traces. Preserve all premises and the weakest scope.
A finite check plus an unbounded simulation establishes no unbounded
property unless the finite instance covers the entire image and the
check itself has adequate evidence. Never convert a tool report into
a Lean axiom. Report empirical comparisons separately.

Use Lean for definitions and proofs. Use Veil for protocols that benefit
from finite exploration or inductive verification. Neither tool is a
runtime dependency. A model can precede the program. A program can
precede its specification. Keep the missing link visible in both cases.
[IronFleet](https://www.microsoft.com/en-us/research/wp-content/uploads/2017/06/ironfleet-cacm.pdf)
shows why a protocol between the implementation and user promise can
make the two proof obligations manageable.

## Acceptance

Prove a property of a handwritten matcher. Show it as model-only.
Connect it to the real matcher, replace the real body with a constant,
and require the connection or implementation property to fail. The
model theorem may remain valid. Reject a request for executable proof
even when all IR claims pass.
