# Formal verification

The [checked export](../0135-checked-lean-export.md) implements the first
step below. It runs the [line matcher](../../../examples/line.alu) and
[proves a length check](../../../examples/websocket/verify/Version.lean) in the WebSocket
handshake. The [report proof](../0136-lean-requests.md) checks every
supplied output reply. The [matcher proof](../0137-matcher-totality.md)
establishes termination and occurrence for every representable input.
The installed proof checks the request trace and result for both
handlers. The [independent retry check](../0138-retry-model.md)
replays a lost reply and finds two ways to charge twice.
The [report refinement](../0139-report-refinement.md) relates every
prefix of one report to an abstract action. [Required Lean proofs](../0140-required-lean-proofs.md)
bind package claims to the checked graph and locked proof inputs.
[Finite checks](../0141-finite-models.md) explore a WebSocket fragment
model and replay the retry counterexample.
[Checksum composition](../0183-rust-checksum-proof.md) supplies the
answer for one reviewed call from the generated Rust entry.

The repository has no payment application.

## Implementation order

| Deliverable | Acceptance gate |
| --- | --- |
| Checked export and small-step library | A constant Boolean function and both arms of a comparison agree with the interpreter. An unsupported operation names its site. |
| First Lean claim | Prove report's failure path with the match outcome and output reply supplied as parameters. Mark both substitutions. A swallowed error must break the proof. |
| Real definitions | Replace the match parameter with the actual loop proof and execute BrokenPipe through a test root. Prove the request trace and result. Compare both engines on matching inputs. |
| Independent protocol check | Pin Veil, demonstrate a successful retry and obtain the duplicate-charge mutation trace. No implementation claim yet. |
| First abstraction | Relate the report trace to one abstract report action. Check each concrete path and retain request multiplicity. Distinguish model evidence from implementation evidence in explain. |
| Production integration | Add locked package jobs, replay and dependency invalidation. Exercise cold and warm runs before enabling reuse. |
| Extensions | Take on the stream loop, scheduling and foreign code separately. Each adds assumptions that must appear in the report. |

Run `cargo build --locked` and `python3 tests/lean.py` with Lean 4.36.0.
The [exporter](../../../src/adr_0102_lean.rs) takes the successful program
after erasure. The [Lean library](../../../verification/Alunan.lean)
defines execution. Run `python3 tests/verification.py` on macOS for
the proof package checks. Run `python3 tests/evidence.py` to follow
the [request bound](../0146-evidence-graphs.md) through the installed handlers.
For Veil, follow the [setup](../0141-finite-models.md#running-the-checks) and run
`python3 tests/finite.py`. [TCP replay](../0142-stream-replay.md) checks one
connection. [Interrupted transfers](../0143-stream-interruptions.md)
compare the interpreter with a native loopback server. [Transition
coverage](../0148-tcp-transition-coverage.md) checks both starting
types and repeated pings on six paths. Run
`python3 tests/progress.py` for [fairness and cycle replay](../0144-progress.md).
Open work includes other simulated providers, stateful handlers,
progress across implementations and the stream loop.

## Decisions

| Record | Purpose |
| --- | --- |
| [0100. Formal verification and trust](0100-verification.md) | Separate claims about a model, checked IR and deployed code. |
| [0101. Executable semantics of checked IR](0101-semantics.md) | Define steps, outcomes and the extraction boundary. |
| [0102. Lean extraction](0102-lean.md) | Generate a typed program and bind proofs to its identity. |
| [0103. Proof obligations and automatic discharge](0103-obligations.md) | Check exact propositions and audit proof dependencies. |
| [0104. State machine extraction](0104-machines.md) | Preserve observations when grouping implementation steps. |
| [0105. Abstraction and refinement proofs](0105-refinement.md) | Check each change of abstraction against the same observations. |
| [0106. Formal models of effects and handlers](0106-effects.md) | Bind external behavior and assumptions to individual operations. |
| [0107. Veil protocol verification](0107-veil.md) | Distinguish finite exploration, induction and kernel evidence. |
| [0108. Scheduling, crashes and recovery](0108-concurrency.md) | Expose interleavings at shared and durable state changes. |
| [0109. Safety, liveness and fairness](0109-progress.md) | Require progress assumptions and exclude invisible divergence. |
| [0110. Verification packages and invalidation](0110-packages.md) | Declare required claims and track all inputs to their evidence. |
| [0111. Verification results and trace replay](0111-diagnostics.md) | Explain failures and test whether a model trace can occur. |
| [0112. Proof and state machine views](0112-views.md) | Trace a business guarantee back to concrete operations. |
| [0113. Rust dependencies in formal proofs](0113-rust.md) | Connect verified Rust definitions through reviewed bridges. |

## Feasibility probe

The following handwritten reduction ran with Lean 4.36.0 in a scratch
directory. It checks the error propagation pattern alone. It omits
requests, matching, extraction and the actual handler.

```lean
def report (hit : Bool) (write : Except Unit Unit) : Except Unit Bool := do
  if !hit then return false
  let _ ← write
  return true

theorem brokenPipe : report true (.error ()) = .error () := by rfl
#print axioms brokenPipe
```

Lean reported no axiom dependencies. Replacing the bind arrow with
`:=` made the equality fail. Keep that distinction in the first
generated test. A failed elaboration can still print a declaration
that depends on sorryAx. Require both successful checking and the
axiom audit.

## Questions that require implementation evidence

* Does Veil enumerate every logical transition? The [lease examples](../../../verification/protocol/Guard.lean)
  cover one enabled and one disabled acquisition. Equivalence for the
  full relation remains open.
* Can a generated monadic view simplify loop proofs enough to justify
  maintaining it? Compare the matcher proof against step lemmas. Keep
  one semantics unless the view comes with a correspondence proof.
* Can a particular Rust extraction and Veil pin share Lean imports?
  Build one clean project with both before promising composition.
  Independent checks remain useful when versions conflict.

The probe establishes no Veil compatibility or compiler correctness.
Record tool revisions, timings, explored states, failure mutations and
remaining premises with each implemented gate. Keep production sources
unchanged when a proof fails until the failure has been classified.
