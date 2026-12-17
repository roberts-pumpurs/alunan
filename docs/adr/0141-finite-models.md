# 0141. Run and replay finite Veil checks

Status: Accepted for deterministic finite action tables on macOS

## Question

Can a ping change the type of a fragmented text message?

```sh
rg -n 'MessageState|isControl|Opcode.Ping' examples/websocket/src/frames.alu
rg -n 'Ping|sameType|interleaved' examples/websocket/model
rg -n 'FragmentCases.interleaved' examples/websocket/verify.py
```

In [Session.run](../../examples/websocket/src/frames.alu), follow a
nonfinal text frame into `MessageState.append`. A ping uses the control
buffer. The continuation uses the original message buffer and fragment
type. Check the [wire test](../../examples/websocket/verify.py) for an
empty first fragment, ping, continuation and final continuation. The
peer expects a pong followed by a text echo containing both bytes.

The [model](../../examples/websocket/model/Fragments.lean) keeps the
expected type separate from the current fragment type. The check
covers nine states and 14 transitions, including repeated pings and
continuations. Setting `corruptOnPing` changes the active type to
binary. The failing trace ends with a binary delivery despite a text
start. The model omits payloads and assumes valid frames and successful
transfers. The wire test checks one real execution of the example.

## Decision

Use the [package rules](0140-required-lean-proofs.md) for a second
kind of required job. The [WebSocket declaration](../../examples/websocket/fragments.toml)
names the model registration and safety predicate independently.

```toml
[verify.fragments]
kind = "veil"
project = "model"
root = "server::server.alu::connection"
replay = "tcp"
model = "FragmentCases"
check = "interleaved"
spec = "Fragments.sameType"
```

The runner imports the model module, resolves `FragmentCases.interleaved`
and applies the named Lean predicate to the selected theory and state.
The [registration](../../examples/websocket/model/FragmentCases.lean)
must name the same predicate. It supplies the generated system, initial
state, action arguments, an independent transition function, observations,
assumptions, bounds and a required witness. Include every nondeterministic
choice in a label. A label must select at most one successor per state.

The optional root records coverage intent. The compiler resolves the
function and binds the trace to the checked crate and its sources. A
comment in that crate can invalidate a trace. This costs a fresh run
but prevents old locations from pointing to different operations.
There is no refinement proof between the model and that root. Read both
the model and the corresponding Alunan functions to check the mapping.
The [retry example](../../verification/retry.toml) omits the root.

## Running the checks

Prepare the dependencies once with Lean 4.36.0 through elan. Review
the pinned [Lake project](../../verification/protocol/lakefile.toml)
and its dependencies first. Lake can fetch packages and run build code.

```sh
cargo build --locked
(cd verification/protocol && lake build Retry)
python3 -u tests/finite.py
```

The [test](../../tests/finite.py) uses temporary packages. Ordinary
WebSocket builds have no model dependency. To inspect the WebSocket
check by hand, start in the repository root and make a private copy.

```sh
alu="$PWD/target/debug/alunan"
export ALUNAN_VEIL_PACKAGES="$PWD/verification/protocol/.lake/packages"
work=$(mktemp -d)
mkdir "$work/websocket" "$work/base64"
cp -R examples/base64/src examples/base64/alunan.toml "$work/base64/"
cp -R examples/websocket/src examples/websocket/model "$work/websocket/"
cat examples/websocket/alunan.toml examples/websocket/fragments.toml > "$work/websocket/alunan.toml"
cd "$work/websocket"
"$alu" verify lock
```

Review the project, prepared libraries and lock. Set
`ALUNAN_VERIFY_TRUST` to the printed ID for the reviewed claim.
Keep the trace outside the model directory.

```sh
"$alu" verify explore fragments --locked --json > trace.json
"$alu" verify replay trace.json --locked
"$alu" verify graph fragments --level protocol --locked > protocol.mmd
"$alu" verify graph fragments --level trace --locked --json > steps.json
```

By default the [loader](../../src/adr_0110_verification/project.rs)
uses the project's `.lake/packages`. The environment variable lets two
projects share one reviewed installation outside their source trees.
The loader requires the pinned Veil dependency graph and detached
revisions for all 12 checkouts. It hashes each compiled Lean library
tree. Review those binaries as tools. The hashes identify what runs
and provide no proof that an artifact came from a particular source.
The verifier compiles the model modules in a fresh directory, with
network and process creation denied. It never runs Lake or an external
solver. The local read and trust limits of ADR 0140 still apply.

## Evidence

The [adapter](../../verification/AlunanFinite.lean) runs Veil's typed
search. A second traversal stores whole states and compares each labeled
successor against the independent function. The [reader](../../src/adr_0110_verification/finite.rs)
checks reachability, distinct labels and destinations. A completed
safety search must agree with the traversal's count and every state
must satisfy the predicate. A successful claim also requires its
witness to reach an accepted state. A cutoff returns unknown.

For a violation the adapter rechecks the generated counterexample. If
the required witness also violates the property, report that path.
This makes the lost reply visible in the [retry fixture](0138-retry-model.md).
The state and transition counts cover the full traversal even when
Veil found a violation early.

| Retry case | States | Transitions | Result |
| --- | ---: | ---: | --- |
| Reuse key A | 1,832 | 6,693 | Established |
| Use B on retry | 2,117 | 7,420 | Violated |
| Ignore provider receipts | 2,028 | 7,207 | Violated |
| Suppress paid updates | 1,568 | 5,913 | Open |
| Stop at depth two | No complete count | No complete count | Unknown |

Replay accepts one version 1 finite record for an established or
violated claim. It rebuilds the graph and follows each recorded label
from the initial state. It compares actor, arguments, observation,
source site, occurrence and successor before checking the final result.
The duplicate trace charges at steps 4 and 11 and loses the reply at
step 5. Moving an acknowledgement before its request fails at step 1.
Replaying a violation still returns one. Invalid or stale input returns
two. With [TCP replay](0142-stream-replay.md), the interpreter then
runs the checked root against the model's simulated stream. An established
safety claim also requires [paths covering every reachable transition](0148-tcp-transition-coverage.md).

The [views](../../src/adr_0110_verification/finite/view.rs) render
Mermaid or versioned JSON. Protocol includes every reachable edge.
Trace allocates a node per occurrence, even if a step returns to the
same state. Node numbers belong to that view of the locked instance.
JSON records the underlying state number, observations and source
sites. Both views mark the implementation link as missing. [Progress jobs](0144-progress.md)
mark pending states and identify the repeating part of a trace.
The views omit concrete Alunan instructions.
