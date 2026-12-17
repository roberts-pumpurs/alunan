# Index a task manifest

Run these commands in `examples/task-index` with Alunan on your path.

```sh
(cd ../tasks && alunan run --locked --bin tasks < ../task-config/tasks.toml)
alunan fmt --check
alunan lint --locked
alunan test --locked
python3 -B verify.py "$(command -v alunan)"
```

The example prints `check`, `format`, `lint` and `test`, one per line.
It starts no jobs. The command accepts up to 16,384 input bytes and 256
tasks. Invalid manifests return 1 with a byte offset and empty stdout.
Input, capacity, allocation and output failures return 2.

## Use the planner

Add `task_index = { path = "../task-index" }` under `[dependencies]` in a
sibling package. Import `task_index::plan` and pass the manifest bytes, an
allocator and a callback. The [tasks command](../tasks/src/main.alu) prints each
name. The [external caller](tests/caller/src/main.alu) checks the names
against its arguments using a fixed arena.

`plan(data, alloc, emit)` needs `Alloc<A>`, `Free<A>` and the callback's
effects. It checks every declaration and dependency before the first
callback. Each call to `emit(position, name)` receives a zero-based plan
position and a slice of the original bytes. Return `false` to stop with
`PlanFailure.Output`. Earlier writes remain visible. Success returns the
number of tasks.

The [verifier](verify.py) uses Python 3.11 or later to compute the
expected order independently. It checks the native `tasks` command and
runs the external caller in native code and the interpreter.
See the [index decision](../../docs/adr/0415-task-index.md#measurements)
for timing commands and the original baseline.
