# 0106. Formal models of effects and handlers

Status: Proposed

[The checked IR prototype](../0136-lean-requests.md) follows capture-free
installations and records supplied replies as assumptions.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Does a successful line request prove bytes reached a terminal?
Search `rg -n 'handler|Output.line|Stdout.line|handle report' examples/line.alu`.
Follow the installation in main. BrokenPipe can reject the request
before any host write. Counting requests answers a different question
than counting writes.

## Decision

Follow actual installations, forwarding and handler state. Execute
supported Alunan bodies. At a selected external boundary require a
named environment relation indexed by operation, target, resource and
contract version. Record the path to the boundary. Replacing an internal
body with a model creates a model claim until a refinement theorem or
an explicit conditional premise connects it.

Each relation declares initial state, preconditions, enabled outcomes,
state updates, visible events, blocking and interruption points. Model
nondeterministic replies universally for safety. Prove the precondition
at every call and that allowed inputs have an outcome or an explicit
waiting state. Reject an empty relation that makes all runs disappear.
Preserve aliasing between grants to the same resource. Scope restriction
limits allowed requests. It implies no durability or delivery guarantee.

For a write distinguish requested bytes, accepted prefix, completion
and the caller's observation. Admit partial progress followed by error
where the host permits it. Check the [host registry](../../host/registry.md)
and provider contract before choosing outcomes. A needs row identifies
possible effects. It cannot supply order, frequency or atomicity.

## Provider assumption for the retry example

Model charge by payment, stable intent key and amount. A first commit
creates one receipt. A repeated key with identical payload returns the
same receipt. Reject conflicting payloads. Scope keys by provider account
and state how long deduplication survives. Allow a lost response after
commit. Prove the caller reuses the key within that interval or restrict
the claim explicitly. The service owner must establish the real provider
contract. A local proof cannot do so.

## Acceptance

Exercise success and BrokenPipe on the same input. Substitute a handler
that reports success without a host write. Keep the request theorem and
reject the delivery claim. Remove provider deduplication and require a
duplicate-charge trace after a lost response. An unmodeled reachable
host request blocks the affected implementation claim.
