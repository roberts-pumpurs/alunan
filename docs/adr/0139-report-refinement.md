# 0139. Preserve every request and reply in a report

Status: Accepted for the checked IR prototype

## Question

Can the reporter write twice or hide a broken pipe and still return
`Ok(true)`? Both mistakes pass a test that checks only the result.

```sh
rg -n 'fn report|Output.line|BrokenPipe' examples/line.alu
rg -n 'handler Sink|fn installed' verification/handlers.alu.in
rg -n 'def exchange|def refines|theorem simulate|theorem violates' verification
cargo build --locked
ELAN_TOOLCHAIN=leanprover/lean4:v4.36.0 python3 tests/lean.py
```

Follow [report](../../examples/line.alu) through the two
[installations](../../verification/handlers.alu.in). Both reach the same
source expression. The graph gives each installation its own caller
and handler. For example, `inst 1 1 0` calls BrokenPipe and `inst 2 1 0`
calls Sink. The three numbers select the function instance, block and
instruction. Each starts at zero. They identify a site within one graph
and can change after an edit.

## Decision

Use [Alunan.V3](../../verification/Alunan.lean). Regenerate earlier
dumps. The [exporter](../../src/adr_0102_lean.rs) includes the version
in the graph digest. The source map labels each declaration, instruction
and exit. Its last two numbers are the original byte range, end excluded.

Calling an installed operation emits a request with the call site,
operation, handler and arguments. The continuation saves the site.
Returning to that continuation emits a reply with the same site and
the actual value before the caller can inspect or replace it. A supplied
answer at an assumed boundary stays a single assumption event with its
arguments and answer. Ordinary calls emit neither request nor reply.
The history keeps equal events in order.

The [model](../../verification/ReportAction.lean) selects one action
using an independent occurrence test. The handler choice matters only
on a match.

| Action | Events in order | Return |
| --- | --- | --- |
| Miss | None | Ok false |
| Sink accepts | Request the entire line, reply Ok unit | Ok true |
| Broken pipe | Request the entire line, reply BrokenPipe | Err BrokenPipe |

The model proves that each action requests at most one write and
excludes a reply as the first event. A separate
[refinement proof](../../verification/Refinement.lean) connects this
model to the exported program. It uses [matcher totality](0137-matcher-totality.md)
and the installed handler proof for all representable byte strings.

* Entry starts with an empty history. Every reachable history is a
  prefix of the action's events. Each step preserves that history,
  appends exactly one allowed event or returns the specified result.
* The proof keeps the interval between request and reply visible. It
  rules out stuck states and proves finite return without fixing a
  search limit for the matcher.
* Filtering a prefix to requests still gives a prefix. This transfers
  the model's upper bound to every reachable state of the checked IR.
  The terminal equality also excludes a missing request on a hit.

## Evidence and limits

The [runner](../../tests/lean.py) prints the model, refinement and
checked IR claims separately. It checks theorem types against the
generated root and prints the elaborated propositions, transitive
axioms, graph and map digests, targets and call sites. Substituting
the model theorem for the implementation theorem fails type checking.
Lean 4.36.0 reported only `propext`, `Classical.choice` and `Quot.sound`
for the refinement and transferred bound on native and wasm32.
The full comparison on arm64 macOS took 35 seconds. It included 33
input cases across Lean, the interpreter and native code.

Three changes preserve the six driver results in the interpreter and
native executable.

* The [duplicate](../../verification/Duplicate.lean) calls Output.line
  again on success. Lean finds two requests on the one-byte exact match.
* The [masked error](../../verification/Masked.lean) changes Sink to
  return BrokenPipe. The caller converts the error to success. The
  request and final value agree with the model, but the reply differs.
  Checking this arm required scalar Result patterns and success payloads
  in the exporter. Projecting a payload from an error gets stuck.
* An extra counter increment in Sink emits no event. The runner checks
  that the addition survived export and the refinement still holds.

The two negative proofs establish concrete counterexamples. A failed
tactic alone would leave the claim open. The proof covers one report
under two capture-free handlers. Sink discards the bytes. The proof
provides no evidence of host delivery, stream processing or correct
native code generation. Package verification commands and stored
evidence remain work under [0110](0100_formal_verification/0110-packages.md)
and [0111](0100_formal_verification/0111-diagnostics.md).
