# 0144. Check eventual completion and replay starvation

Status: Accepted for deterministic finite Veil models on macOS

## Question

If every fragment preserves the message type, will the echo server
eventually deliver the message?

```sh
rg -n 'Continue|Finish|pending|weakFair' examples/websocket/model
rg -n 'MessageState|onMessage|deliver' examples/websocket/src/frames.alu
rg -n 'Postpone|RetryLocal|workersAndClock|provider' verification/protocol
```

Follow `StartText` in the [model](../../examples/websocket/model/FragmentCases.lean).
The peer can send empty, nonfinal continuations forever. Each one leaves
the message pending. In [Session](../../examples/websocket/src/frames.alu),
follow the final bit to see when the handler receives a message.
A limit on payload bytes alone cannot force an empty fragment to be final.

## Decision

A [finite job](0141-finite-models.md) can name a predicate on the
model state. The [delivery job](../../examples/websocket/progress.toml)
adds this line to its Veil declaration.

```toml
progress = "FragmentCases.pending"
```

Check safety first. After a complete search, require that on every
admitted run, every pending state eventually reaches a state where
the predicate is false. The [Lean adapter](../../verification/AlunanFinite.lean)
checks this formula with Veil's temporal checker. A terminal state
without successors repeats forever. A nonterminal state without
successors fails the check. A cutoff returns unknown.

The case lists exact actions under `weakFair`, including their arguments.
If an action stays enabled, the run must eventually take it. A run
can skip an action that becomes disabled repeatedly. No assumption
applies by default. Reject duplicate or unreachable fairness labels.
Require a separate accepted witness that enters and clears the pending
state. Without one the job stays open even if the formula holds.

The [Rust checker](../../src/adr_0110_verification/finite/progress.rs)
searches the reachable graph for a cycle that stays pending. For each
strongly connected component, every fair action must have an edge
inside the component or a state where the action is disabled. Count
exits when checking whether an action is enabled. Otherwise the checker
could report starvation while ignoring a continuously enabled exit.
Connect these witnesses into a closed walk and record a path to it
from the initial state. Reject any disagreement with Veil.

This second search costs memory for the graph. It gives the reader a
trace with the actor, action and source site for each step. The path
need not be shortest. In JSON, `trace.cycle_start` counts the actions
before the repeat begins. A value equal to the step count means the
terminal state repeats without another action. The trace view draws
a repeat arrow. Replay checks every step, the repeated state, the
pending predicate and each fairness condition against the rebuilt
graph. Changing the premises invalidates the trace.

## Checks

Follow the [Veil setup](0141-finite-models.md#running-the-checks) and
run `python3 -u tests/progress.py` from the repository root. To inspect
delivery by hand, use `progress.toml` in place of `fragments.toml` in
those commands and select `delivery`. To see the counterexample, change
the check to `endless` in the temporary manifest, lock and review again.

| Case | Result |
| --- | --- |
| `endless` | Start text, then repeat a continuation forever. |
| `eventuallyFinal` | Weak fairness of `Finish` suffices. Veil explores 13 product states over nine fragment states. |
| `delayed` | Acquire a lease, then repeat `Postpone`. |
| `noProvider` | A request can wait forever despite worker and clock fairness. |
| `spinning` | A prepared worker can repeat `RetryLocal` without submitting a request. |
| `fair` | Every accepted payment reaches Paid or Exhausted. Veil explores 1,845 product states over 1,832 retry states. |

The [settlement job](../../verification/progress.toml) starts the
obligation at first acquisition. Its [case](../../verification/protocol/RetryCases.lean)
adds 1,560 postponement edges to the [retry model](0138-retry-model.md).
Each of the 16 fairness premises is the only fair action enabled in
some pending state. Dropping that premise admits an infinite wait
there. The set need not be unique. For example, either worker could
take the acquisition obligation. The success witness loses a reply
and still records payment. Exhaustion also clears the obligation.

## Limits

These checks concern the model. The real peer can withhold the final
fragment. The native worker can lose a time slice. Each path in
[TCP replay](0148-tcp-transition-coverage.md) ends after a finite
exchange. A progress claim needs a separate job to check repeating
cycles. The [worker tests](0089-connection-scheduling.md)
interrupt poll while a task is runnable or a deadline has elapsed.
They cover those dispatch decisions. Transferring a progress claim
to the implementation still requires the [fairness argument](0100_formal_verification/0109-progress.md)
for concrete runs.
