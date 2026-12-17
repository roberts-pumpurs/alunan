# 0148. Replay every reachable TCP model transition

Status: Accepted for finite TCP safety checks on macOS

[Native dispatch](0182-native-dispatch.md) also checks storage and
wire observations from two interleaved connections and a
[replacement in the same slot](0186-slot-reuse.md).

## Question

If the echo handler always sends text, which check catches the first
binary reply?

```sh
rg -n 'witness|StartBinary|Finish|wire' examples/websocket/model/FragmentCases.lean
rg -n 'deliver|message.frame' examples/websocket/src/bin/server.alu
rg -n 'textMessage|binaryMessage' tests/finite.py
rg -n 'cover|replay_tcp|emit_replays' src/adr_0110_verification/finite
```

The [witness](../../examples/websocket/model/FragmentCases.lean)
starts with text. Rebuilding every reply with `textMessage` in
[Echo.deliver](../../examples/websocket/src/bin/server.alu) passes
all 45 runs of that witness. The model still established its safety
property. It distinguishes text and binary even if the server ignores
the distinction.

## Interleaved sessions

Search for `rememberFirst`, `Sessions` and `finishOpcode` in the
[executable model](../../examples/websocket/model/FragmentCases.lean).
A start sets the expected type. Every other enabled frame preserves it.
The active and delivered types must each be idle or equal to that type.
Induction over any finite sequence of session and frame choices proves
`Fragments.sameType` for every session. A step changes only the selected
identity. [Dispatch](0235-consecutive-fragment-sequences.md) reuses the
same identity across consecutive fragmented messages.

The final reply theorem checks the first output byte of the selected
stream encoder. Changing the binary opcode to text fails compilation
before exploration. Changing the Alunan reply instead fails replay.
Neither result proves isolation in the native scheduler.

## Decision

For a package with [TCP replay](0143-stream-interruptions.md), keep
the selected witness first. When Veil establishes safety, also replay
a set of paths covering every reachable transition. A transition is
a source state and a deterministic action label. A ping during a
binary message and a ping during a text message need separate checks.

The [planner](../../src/adr_0110_verification/finite/coverage.rs)
marks the transitions on the witness. It visits self-loops first,
then the other edges in graph order. For each uncovered edge it
finds a shortest route from the initial state to the source, takes
the edge and follows a shortest route to a state with no successors.
It marks every transition on this path. Shortest routes alone would
skip self-loops. Graph order breaks ties, so a change to the model's
label order can change which paths run.

Start each [interpreter run](../../src/adr_0036_compiler_architecture/interpret/replay.rs)
with a fresh stream. Apply the same setup, finish, transfer schedules
and interruption rules to each path. The model can still fail on its
own. In that case replay the counterexample to explain the failure.

Keep the limit of 64 runs per path. Allow up to 512 runs across the
job. This fits eight full paths. Bound the total request history at
262,144 events, the previous maximum of 64 runs of 4,096 requests.
If a generated path cannot finish or exceeds a limit, return status 2
and retain the model result. A byte mismatch returns 1. Both prevent
installation and launch.

## Reading the result

Follow the [setup](0141-finite-models.md#running-the-checks) to prepare
a private package and its trace. Run these commands in the copy.

```sh
"$alu" verify replay trace.json --locked --json > replay.json
"$alu" verify graph fragments --level protocol --locked --json > protocol.json
```

In JSON version 1, `trace` and `concrete` describe the selected path.
Each entry of `additional_paths` has its own trace and concrete runs.
Match each step's `source` and `edge.label` to `from` and `label` in
the protocol graph. The request phase indexes steps within that path.
Read `outcome` for the model, each run's outcome for the implementation
and `replay_diagnostic` for incomplete coverage. The verifier regenerates
the paths from the locked graph. The [lock](../../src/adr_0110_verification/project.rs)
includes the planner. Review changed verification locks before use.

## Evidence

Run `python3 -B -u tests/finite.py` after the setup above. The
[test](../../tests/finite.py) compares the steps and wire bytes with
all 14 transitions of the nine-state graph. For each starting type it
exercises the following paths after the first fragment.

| Remaining actions | Runs per type |
| --- | ---: |
| Continue, Finish | 42 |
| Ping, Continue, Finish | 45 |
| Ping, Ping, Finish | 42 |

These counts include an [upgrade timeout](0151-tcp-read-deadlines.md)
on each path under each of the three schedules.

The [native comparison](../../tests/stream_replay.py) checks all 258
replies through EOF. The always-text mutation fails 54 runs. On the
shortest binary path, step 3 expects byte `0x82` and gets `0x81`.
Earlier interruptions can end a run before the server sends the echo.

The test also changes the model to allow only text messages to finish.
The model still satisfies the type property. Its text witness matches
every reply. The binary branch has no path to a terminal state, so
`alunan check` returns 2 and identifies the stranded action.

These paths cover the transitions in this finite graph. They leave
other orderings, payloads, unbounded repetition and interleavings
between connections open. A general [refinement proof](0100_formal_verification/0105-refinement.md)
would also have to relate every allowed server step to the model.
