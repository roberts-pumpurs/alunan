# 0408. Check the task state at cancellation and completion

## Question

If a build stops with one running task and one pending task, can the
running task still finish? Can its completion make the other task eligible?

```sh
rg -n 'fn (cancel|finish|claim|marker)|State\.(Running|Pending)' examples/task-graph/src/schedule.alu
rg -n 'testCancelWhileRunning|testInvalidCompletions' examples/task-graph/tests/schedule.alu
rg -n 'bind_parameters|enum_member' src/adr_0102_lean.rs
rg -n 'Ty.limit|Program.wellFormed|def returning' verification/Alunan.lean
```

Follow [marker](../../examples/task-graph/src/schedule.alu) to read
the state bytes. Cancellation changes `[0, 1]` to `[4, 1]`. A successful
completion at index one then gives `[4, 2]`. The guard in `claim`
requires a pending task, so it cannot start the cancelled task.
[ADR 0401](0401-task-graph.md) explains why one coordinator must
serialize these calls.

## Decision

Extract `cancel` and `finish` through the package that imports them.
Use the checked body of `State.marker` at each call. The byte values in
the specification are independent expectations. Replacing the helper
with those values during export would hide a change to the encoding.

```sh
A="$PWD/target/debug/alunan"
(
    cd examples/task-graph/tests/caller
    "$A" dump-lean --machine --item cancel --locked
    "$A" dump-lean --machine --item finish --locked
)
```

For `--machine`, the [exporter](../../src/adr_0102_lean.rs) relaxes
the [root restriction](0196-mutable-call-loans.md) for one exclusive
`&mut [u8]` parameter. The caller lends the entire input for the call.
A second slice would require a rule for aliasing between inputs.
Checked helpers still use the [range checks](0197-mutable-ranges.md).
An assumed reply cannot stand in for a helper that writes to a slice.

The [Lean checker](../../verification/Alunan.lean) keeps a fieldless
enum's checked name and ordered variant names. It bounds each tag by
the number of variants and requires the same declaration for equality.
This distinguishes two enums that use the same numbers. The export
encodes names as byte lists. Use the source map to find the original
match and follow its parameter type to the enum declaration.

The [machine path](0181-machine-paths.md) records the active frame
before each step. On a successful root return, read the first parameter
in the last frame. That slot contains the caller's final bytes.
The return value alone cannot distinguish a correct cancellation from
one that leaves a pending task untouched. Keeping the path costs
memory proportional to the recorded execution.

## Checks and limits

Run these commands at the repository root with Lean 4.36.0 on the path.

```sh
cargo build --locked
python3 -Bu tests/task_machine.py
cargo test --locked --test lean
python3 -Bu tests/lean.py
```

The [33 inputs](../../verification/TaskCases.lean) cover the empty
slice, every sequence of one or two task markers, and two seven-byte
slices that include 255, an unknown marker.
Each input has one cancellation check. The 204 completion checks cover
both outcomes at every index through the first out-of-bounds index.
The runner compares each return value and every byte with the
interpreter and native code.
The [test caller](../../verification/task-machine.alu.in) imports
the same package and lends a slice starting at byte two.

Each call has 512 machine steps to return without events.
[Cancellation](../../verification/TaskCancel.lean) retires only pending
tasks. [Completion](../../verification/TaskFinish.lean) accepts only
an in-bounds running task and changes only that slot. The runner audits
the kernel proofs and two counterexamples. In one temporary copy,
`cancel` writes `Failed` in place of `Cancelled`. In another, `finish`
marks a failed task as `Succeeded`. Each change preserves the return
value and breaks the state check.

[ADR 0416](0416-task-eligibility.md) checks `claim` and `ready` with
the caller's dependency lookup on ten inputs. Arbitrary lengths, process
launch, termination and eventual completion remain open.
In a separate [engine test](../../tests/task_machine.py),
the original caller cancels while `build` and `test` run. It must wait
for both tasks and refuse to start the independent `docs` task or the
dependent `verify` task.
