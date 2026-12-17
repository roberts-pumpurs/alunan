# 0138. Check retries after a lost reply

Status: Accepted for the finite protocol fixture

## Question

If the provider charged the payment and the reply disappeared, can the
second worker collect a receipt without charging again?

```sh
rg -n 'action (Prepare|Commit|Lose|Acknowledge)|commits' verification/protocol/Retry.lean
rg -n 'lostReply|hasWitness|checkRecovery' verification/protocol/Check.lean
cd verification/protocol
lake build Retry
lake env lean --run Check.lean
```

Follow the durable intent through the local key, queued request and
provider receipt in [Retry.lean](../../verification/protocol/Retry.lean).
The counter records charges for the payment across both keys. A paid
flag alone hides a second charge. Keeping the provider separate means
the reader must also follow replies by epoch.

## Decision

Keep the [Veil dependency](../../verification/protocol/lakefile.toml)
in its own Lake project with Lean 4.36.0. The ordinary compiler and
applications have no dependency on either tool. The
[checker](../../verification/protocol/Check.lean) uses the typed search
result behind [Veil's model checker](https://github.com/verse-lab/veil/blob/d618dab314bf67d96f78e1ef226e9b2eb45f9080/docs/ModelChecker-Guide.md).
Only complete exploration can establish finite safety. The retry claim
also requires a replay that reaches paid after losing the first reply.

Use [the recovery actions](0100_formal_verification/0108-concurrency.md)
with one account, one payment and one fixed amount. No other payload can
enter the model. Receipts last the entire run. Each action is atomic.
The workers start idle with no keys. The lease, intent, queues and
receipt set start empty. There are two attempts, at most one worker
crash and at most one lost reply.

* Acquisition assigns epoch 1 or 2. Expiry is an independent scheduler
  choice with no clock bound. A prepared worker can still send after
  expiry. A crash clears the worker's key and epoch. Reap releases an
  expired lease if its owner has disappeared.
* Commit consumes one request. A receipt for the same key suppresses
  another charge. Acknowledgement requires a waiting worker with the
  current unexpired lease to mark the payment paid. Timeout leaves any
  request in flight.
* Exhaustion requires two attempts, idle workers, no lease, no queued
  work and no recorded success. The provider may already have charged.

## Evidence

A second traversal compares the complete set of labelled successors
against a separately written function for all 29 action and argument
combinations at every reachable state. It keeps whole states and
continues past violations. The [progress cases](0144-progress.md)
added three choices that stay disabled in the table below. The table
counts distinct states in each category. A paid state can also have
two charges.

| Change from key reuse | States | Transitions | Two charges | Paid | Exhausted |
| --- | ---: | ---: | ---: | ---: | ---: |
| None | 1,832 | 6,693 | 0 | 264 | 7 |
| Use B on retry | 2,117 | 7,420 | 622 | 297 | 13 |
| Disable provider deduplication | 2,028 | 7,207 | 622 | 286 | 11 |
| Suppress paid updates | 1,568 | 5,913 | 0 | 0 | 7 |

On arm64 macOS the check took 5.5 seconds after the Lake build.
Veil exhausted the first and last instances. Both other searches
stopped at a violation. The adapter checks every recorded step and
replays the trace against the generated actions.

The successful replay uses A twice. The second commit returns the
existing receipt. Both duplicate mutations charge twice on this path.

```text
Acquire First   Prepare First   Send First   Commit 1   Lose 1
Timeout First   Finish First
Acquire Second  Prepare Second  Send Second  Commit 2   Acknowledge 2   Finish Second
```

Both counterexamples found by Veil need only expiry between commits.

```text
Acquire First   Prepare First   Send First   Commit 1   Expire
Acquire Second  Prepare Second  Send Second  Commit 2
```

The checks also replay a crash before send, commit after a crash,
a stale reply after takeover and exhaustion after both workers time
out. A search limited to depth two visited 25 states. It and cancellation
give an unknown result. Truncating a counterexample fails replay.
Suppressing paid updates removes every success witness. Allowing a
second loss in the reference function caused a transition mismatch.

## Trust boundary

[Guard.lean](../../verification/protocol/Guard.lean) proves two facts
about Veil's generated logical relation `NextTr`. The first worker can
acquire at the start. The second cannot acquire while that lease is
held. Lean reports `propext`, `Classical.choice` and `Quot.sound`.
The checker compares those examples with the executable tables.

We trust the executable enumerator, the checker and the independent
comparison for the finite result. The guard proofs cover two cases.
Equivalence of the full logical and executable relations remains open.
The payment is fictional. No result here establishes provider behavior,
eventual progress or correctness of an Alunan implementation.
