# 0105. Abstraction and refinement proofs

Status: Proposed

[Live storage](../0214-live-dispatch-storage.md) tracks arbitrary finite histories in the model and checks observed native allocation, replies and retirement.

[Native dispatch](../0182-native-dispatch.md) checks two live
connections on one worker against the fragment model, including
[slot reuse](../0186-slot-reuse.md).

[The first refinement](../0139-report-refinement.md) transfers a
request bound from a single report action to the checked program.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Can a model forget pending bytes once a chunk ends?
Search `rg -n 'pending.clear|appendGrowing|pending.bytes' examples/stream.alu`.
Follow the call that emits a line before clearing the buffer. A count of
completed lines cannot establish that the emitted bytes were correct.

## Decision

Keep a reviewed observation function for each level and the promised
property at the top. An agent supplies a projection or a relation R
between concrete and abstract states. Generate the following obligations
for each adjacent pair, using [refinement mappings](https://lamport.azurewebsites.net/pubs/abadi-existence.pdf).

1. Every permitted concrete start relates to an allowed abstract start.
2. Given related states and a concrete step, exhibit a finite abstract
   path ending in related states with equal projected event sequences.
   Zero abstract steps require no projected event and continued agreement.
3. Match terminal results, failures and relevant final observations.
   Exclude stuck states. Account for observable deadlock explicitly.
4. Prove that the abstract property implies the requested concrete
   property under this relation. A claim about money cannot silently
   switch its observer from provider charges to database receipts.

Compose simulations by existentially quantifying intermediate states.
Check matching initial assumptions, event encodings and property types.
For progress also require [divergence and fairness evidence](0109-progress.md).
A simulation in this direction transfers universal safety. It does not
make every abstract trace realizable. Replay witnesses separately.

## Worked relation

For the stream example maintain that consumed bytes equal the concatenation
of all completed lines with their delimiters and the current suffix.
Inside the inner loop the suffix includes pending plus the unreported
portion of the chunk up to the scan cursor. Keep unread bytes in the
input model. Relate a report in flight to an abstract pending emission.
On success advance the abstract output once. Treat the subsequent clear
as silent only after accounting for the cursor and outstanding bytes.
Use separate failure states when the property includes write errors.

For a payment model retain an observer of provider commits per payment,
capped at two for an at-most-once property. Prove the cap commutes with
each increment. Hiding retries is valid only if their observable commits
remain in the trace. An agent can add history derived from earlier events
without changing production storage. If a forward simulation needs future
knowledge, leave it open or supply a separate Lean trace proof.

## Acceptance

Drop the suffix and show a split line that breaks the relation. Merge two
charges into a Boolean paid flag and require the event or property proof
to fail. Insert an invisible counter update and keep the safety proof.
An infinite sequence of such updates must still challenge liveness.
