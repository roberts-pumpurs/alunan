# 0416. Check which task can start after failure or cancellation

## Question

In `a b;b`, task `a` depends on task `b`. Can `a` start after `b`
fails? What if the coordinator cancels `a` while `b` runs and `b`
then succeeds?

```sh
rg -n 'fn (claim|ready|marker)|State.Succeeded' examples/task-graph/src/schedule.alu
rg -n 'fn (edge|required|nameEnd)|reference\(' examples/task-graph/src/graph.alu
rg -n 'fn reference|claim\(' examples/task-graph/tests/caller/src/main.alu verification/task-claim.alu.in
rg -n 'a b;b|theorem eligible' verification/TaskClaim.lean
```

Follow [`claim`](../../examples/task-graph/src/schedule.alu) to the
pending marker check. Then follow `ready` into
[`edge`](../../examples/task-graph/src/graph.alu).
The [caller's `reference`](../../examples/task-graph/tests/caller/src/main.alu)
returns the byte range of a name in slot zero or a dependency in a
later slot. `edge` matches the dependency against task names.
Only marker 2 at the matching index satisfies `ready`.

With markers `[0, 3]`, task `b` failed. The scheduler returns `Done`
and leaves both markers unchanged. After
[cancellation and completion](0408-task-machine.md), the markers
change from `[4, 1]` to `[4, 2]`. The scheduler returns `Wait` before
completion and `Done` afterwards. A pending `a` in `[0, 2]` instead
gets `Start(0)` and the markers become `[1, 2]`.

## Decision

The [test](../../tests/task_machine.py) keeps the caller's helpers in
a temporary copy and replaces its entry point. The
[checked function `choose`](../../verification/task-claim.alu.in)
binds `reference` and passes the caller's state slice to `claim`.
The test runs `dump-lean --machine --item choose --locked` and checks
the source map for the scheduler, marker, callback and graph helpers.
Lean requires an empty list of assumptions.

```sh
rg -n 'MachineHelper|callback_offset|Provider::Parameter' src/adr_0102_lean/calls.rs
rg -n 'payload_family|word_pair' src/adr_0102_lean.rs
rg -n 'variantFields|variantCtor|wordField|returning' verification/Alunan.lean
```

The [exporter](../../src/adr_0102_lean/calls.rs) selects each callback
body at the call site. Follow the callback argument through `claim`,
`ready` and `edge` to see which body runs. A search for `reference`
in `graph.alu` alone cannot identify it. Each choice can add another
copy of a helper to the export. The machine uses ordinary calls and
needs no runtime function table.

The compiler checks the bounds on `fieldEnd`, `find` and `nameEnd`
at their definitions and call sites. Machine export accepts those
bounds inside pure helpers when the graph has no assumptions. A root
has no checked caller, so the exporter still rejects such bounds there.
It also rejects unbound callbacks and callbacks with bound arguments.

The [machine](../../verification/Alunan.lean) keeps both `usize` fields
of `Span`. The [exporter](../../src/adr_0102_lean.rs) accepts one
variant with a `usize` payload alongside fieldless variants, as in
`Launch` and `Lookup`. It also accepts a single variant with a `usize`
and a fieldless enum, as in `GraphError.At`. The
[observer](../../verification/TaskLaunch.lean) decodes the result and
reads the second parameter in the last root frame. That slot contains
the bytes restored after `claim` returns.

## Checks and limits

Run these commands at the repository root with Lean 4.36.0 on the path.

```sh
cargo build --locked
python3 -Bu tests/task_machine.py
cargo test --locked --test lean
python3 -Bu tests/lean.py
```

The [ten cases](../../verification/TaskClaim.lean) include a forward
dependency, two prerequisites and a missing name at byte two.
Each call must return within 4,096 machine steps without events.
The test compares the decision, any index or error offset and every
marker with the interpreter and native code.

In a temporary copy, let `ready` accept a failed prerequisite.
Lean must prove that `[0, 3]` now yields `Start(0)` and `[1, 3]`
and reject the original eligibility theorem on that same export.
The runner audits the proof dependencies, including the counterexample.

These checks cover individual calls at the listed states. They leave
arbitrary graphs, other callbacks, process launch and eventual
completion open.
