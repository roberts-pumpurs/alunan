# 0146. Trace a claim to its proof or model

Status: Accepted for locked Lean and Veil jobs on macOS

## Question

Does the request bound for one line follow from counting requests
in the model alone?

```sh
rg -n 'oneRequest|reportRefines|installedCorrect|transfer|singleRequest' verification/*.lean
cargo build --locked
python3 tests/evidence.py
```

[Refinement.oneRequest](../../verification/Refinement.lean) applies
[transfer](../../verification/ReportAction.lean) to a proof that
the installed handlers refine the model. Follow the premise through
[installedCorrect](../../verification/Installed.lean). The model lemma
`singleRequest` counts requests in one abstract action. The refinement
relates every prefix of the checked run to that action. The
[test](../../tests/evidence.py) removes the refinement and checks that
the request bound stays open.

## Decision

After [reviewing and locking a claim](0140-required-lean-proofs.md#review-and-execution),
run the following commands in the package that declares it. This
example uses the [WebSocket version claim](../../examples/websocket/verification.toml).

```sh
alunan verify graph version --level evidence --locked > version.mmd
alunan verify graph version --level evidence --locked --json > version.json
```

The command runs the selected job again. It returns the job's exit
status. JSON version 1 includes the ordinary evidence record, ordered
nodes and edges, and a truncation flag. The renderer keeps every
project dependency and trace occurrence. The subject digest identifies
the checked program. Moving a definition with a comment changes its
source map and leaves the proof edges intact.

The [audit](../../verification/Audit.lean) starts at both the declared
specification and the theorem. It reads Lean's elaborated terms.
A signature edge records a reference in the type. A proof or definition
edge records a reference in the body. For inductive types the audit
also follows constructors. The defining module locates the file even
when the declaration uses another namespace. Imported helpers that
neither root uses have no node. They still affect the lock.

For each project declaration, follow the transitive axiom edges to
see which Lean axioms it uses. The [version proof](../../examples/websocket/verify/Version.lean)
uses `Classical.choice`, `Quot.sound` and `propext`. Its
[specification](../../examples/websocket/verify/Specification.lean)
uses only `propext`. The usual axiom policy applies to both roots.
A specification can pass an axiom to a function that ignores its
argument and reduces to `True`. The proof of `True` uses no axioms.
The [package test](../../tests/verification.py) checks that the
compiler still rejects the specification.

The [renderer](../../src/adr_0110_verification/evidence.rs) groups
references to the generated subject, Alunan semantics and Lean library
at those boundaries. JSON retains each referenced name and module
and the printed types of project declarations. Read those files to
follow a definition beyond a boundary. Mermaid shows the smaller
graph. Arrows point to dependencies. Use a trace for execution order.

A proved edge records a checked dependency. A conditional edge names
an axiom or evidence within a finite instance. An unlinked edge marks
a gap. If a proof fails or approval is missing, the graph shows the
requested subject, specification and missing proof. The diagnostic
in JSON explains the failure. An invalid manifest or missing lock
can stop the command before a graph exists.

## Finite models

Use `--level evidence` with the [fragment claim](../../examples/websocket/fragments.toml)
to see the bounds, assumptions, property and model trace. A progress
claim also shows its weak fairness assumptions and the entry to a
failing cycle. A terminal state can repeat without a new action.

The occurrence number joins a model action to the same step in
`--level trace` for the same claim and instance. The
[retry test](../../tests/finite.py) preserves the two commits at steps
4 and 11. The model site alone cannot distinguish repeated actions.
The successful `twoWorkers` check relies on durable provider receipts.
Read [the instance](../../verification/protocol/RetryCases.lean) and
follow `Commit` in [the model](../../verification/protocol/Retry.lean)
to see how that assumption affects a second request. A search that
hits its cutoff leaves the claim unlinked and supplies no trace.

The graph marks the link to a declared implementation root as missing.
It runs no TCP replay. [Replaying specific exchanges](0143-stream-interruptions.md)
checks those executions. Transferring a finite property to all server
runs still requires a refinement proof.
