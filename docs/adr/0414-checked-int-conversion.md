# 0414. Convert a bounded usize to Int

## Question

How can the [task runner](../../examples/tasks/src/bin/run.alu) preserve
all 256 exit codes and return 2 for an invalid status?

```sh
rg -n 'firstFailure|exitStatus' examples/tasks/src/bin/run.alu
rg -n 'toInt|ToInt' src tests
rg -n 'sign_bit|fn maximum' src/adr_0059_compiler_data.rs src/adr_0069_compilation_targets.rs
rg -n 'Op::Convert' src
```

Follow `result.status` through `firstFailure` to `exitStatus`. The host
reports a `usize`. The [command entry point](0072-program-entry-points.md)
expects an `Int` between 0 and 255. The runner can express its policy
with one guard.

```alu
fn exitStatus(status: usize) -> Int {
    if status <= 255 { toInt(status) } else { 2 }
}
```

## Decision

`toInt(x)` takes one `usize` and returns the same value as an `Int`.
The [constraint checker](../../src/adr_0061_constraint_checking.rs)
must prove that the value fits on every path to the call. A `usize`
is nonnegative. The largest value that fits is 2,147,483,647 on
wasm32 and 9,223,372,036,854,775,807 on 64-bit targets.

The guard enforces the runner's narrower limit. For example, 256 fits
an `Int` on both targets, but the runner returns 2. An unguarded
`toInt(status)` on an unrestricted parameter fails at compile time.

## Tradeoffs

The [unsigned conversions](0114-unsigned-bits.md) cannot produce an
`Int`. Using `lowByte` before the guard would turn 511 into 255.
An implicit conversion would hide where the compiler needs a proof.
The explicit call reserves the name `toInt`. A reader must still
follow the guard or parameter bound and check the selected target.

The interpreter keeps the scalar value. The C backend converts it to
`intptr_t` without another branch. Lean export rejects numeric
conversions, including `toInt`.

## Checks

Run `cargo test --locked --bin alunan --test incremental to_int`.
The tests remove and restore the guard, reassign a guarded variable
and switch targets with the same source. The value 2,147,483,648
must pass on a 64-bit target and fail on wasm32.

Run `cargo test --locked --test checked_int` to compare the
[guarded calls](../../tests/programs/checked-int.alu) in the interpreter
and native code on arm64 macOS. The test also checks that the generated
C has one branch in `exitStatus` and that Lean export fails at the call.

For the runner check, replace `exitStatus` in a temporary copy of
[the package](../../examples/tasks) with the function above. Build
with `alunan build --locked --bin run`. Use `task` and `invoke` in
[the runner test](../../examples/tasks/verify_run.py) to launch
[the probe](../../examples/tasks/run_probe.py) once per status from 0 through 255.
Check the exit code and both output streams. The launch log must
contain each task name once, in order.
