# 1207. Check inference at the caller

## Why does naming the missing event ID break the issue writer?

```sh
rg -n 'fn issueJson|writeJson\(|eventId != 0' examples/issue-api/src/json.alu
```

In [`issueJson`](../../examples/issue-api/src/json.alu), follow the fifth
argument, `0`, to the parameter `eventId: u64`. The writer skips the
event field for zero. Moving the same value into `let noEvent = 0;`
loses the parameter's type at the literal. The checker now reports
`expected u64, found usize` at the use of `noEvent`.

```sh
rg -n 'fn (call_arguments|argument|expect|literal)\(|Statement::Let\(' src/adr_0036_compiler_architecture/lower.rs
```

Follow [`argument`](../../src/adr_0036_compiler_architecture/lower.rs)
through `expect` to `literal`. An annotated `let` supplies the same
context. For the unannotated binding, follow `self.expr(value)` instead.
The checker can determine the local's type without searching the rest
of the function. Reading a bare literal at a call still requires a
lookup of the parameter. Writing `0u64` keeps the type visible at
the initializer.

## Decision

Pair the [v1 rules](../reference/types.md) with checks of the original
caller and edits to its arguments. For each rejection, compare the
[diagnostic](0700-check-diagnostics.md) with the saved source. A failure
at the declaration would miss a change in how the checker uses the
parameter at the call.

## Why does the checker reject `first(rows, edgeTarget)`?

```sh
rg -n 'fn blocker|let edge = edges|state\[edge.target\]|struct (Edge|Range)|Edge \{ target,' examples/task-index/src
rg -n 'fn (plan|first|edgeTarget|rowLimit)|first\(|fn index|Hit<' tests/conformance/types/check.py
```

Follow `rows: &[Range]` in the [reduced planner](../../tests/conformance/types/check.py)
to `items: &[T]` in `first`. The read copies a `Range` but
`edgeTarget` takes an `Edge`. The test checks the label on the
argument and the related label on the callback declaration.
Searching for `Range` alone misses the indexed read inside `first`.

```sh
rg -n 'fn (generic_call|callback_argument)|Input::Slice|pattern.substitute|\.output$' src/adr_0036_compiler_architecture/lower/{generics,callbacks}.rs
rg -n 'fn construct|template.arguments|pattern.infer' src/adr_0036_compiler_architecture/lower/records.rs
```

In [`generic_call`](../../src/adr_0036_compiler_architecture/lower/generics.rs),
the slice supplies the element type before [`callback_argument`](../../src/adr_0036_compiler_architecture/lower/callbacks.rs)
checks the named function. This keeps the type check at compile time.
In the `Hit` case, follow the expected result through `template.output`
and the argument pattern to the [constructor](../../src/adr_0036_compiler_architecture/lower/records.rs).
Moving the constructor into an unannotated local cuts off that context.

The small planner uses the two record declarations from the
[task index](../../examples/task-index/src/index.alu) and one read from
the [generic fold](0301-copy-record-slices.md). It isolates the
callback mismatch from sequence allocation and cleanup. The copies
can drift if the planner changes. Compare the fields with the original
declarations when updating the test.

## Which path comes first if both programs return zero?

```sh
rg -n 'fn (before|merge)|let [ab] = |return a < b|return a == ' examples/search/src/paths.alu
rg -n 'printFirst|reversed_order|execute\(' tests/conformance/types
```

Follow the call from `merge` to [`before`](../../examples/search/src/paths.alu).
The [caller](../../tests/conformance/types/paths.alu) puts byte 128 on
the left and 127 on the right. After the common prefix `src/`, neither
byte ends a component. Reversing the comparison picks the left path.
For `src/a-` and `src/a/f`, the slash decides the order before the
comparison runs.

The [test](../../tests/conformance/types/engines.py) extracts the current
comparator into a standalone file. A rename or a change to the comparison
can require an update to the extraction or edit. The [runner](../../tests/conformance/run.py)
clears `PATH` for `alunan run` and builds a native executable separately.
Both engines share lowering, so each must match the expected bytes.
The test skips directory traversal and the rest of the merge.
