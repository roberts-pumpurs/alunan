# 0023. Mix shared and exclusive field borrows in one parameter

Status: Accepted

## Context

Can grep count a match while the printer still borrows the line?
Search for `fn scanLine` and check how it borrows `buffer`. Then follow
the printer's borrow to its last use. The scanner needs exclusive access
to the count while both operations can share the buffer.

## Decision

Mark each borrowed field with `&` or `&mut` inside `only`, even when
all fields need the same access. This replaces the earlier shorthand
in [ADR 0022](0022-receiver-fields.md). Keep `&self` and `&mut self` for
whole receivers.

Use the same list on a method and a free function. These are alternative
implementations of one operation on [`SearchState`](0021-typed-remainders.md).
Assume the buffer holds one complete line.

```text
impl SearchState {
    fn scanLine(self only { &pattern, &buffer, &mut count }) -> Unit {
        if contains(&self.buffer, &self.pattern) {
            self.count += 1
        }
    }
}

fn scanLine(state: SearchState only { &pattern, &buffer, &mut count }) -> Unit {
    if contains(&state.buffer, &state.pattern) {
        state.count += 1
    }
}
```

Both forms lend the same fields. The body uses ordinary field access.
Neither form moves the owner. Reject duplicate fields and a mixture of
bare and borrowed names inside the list. This keeps the owned type
`SearchState only { count }` distinct from a list of borrows.

Check calls inside the body too. Calling `hits()` is legal because
the exclusive borrow of `count` allows a temporary shared borrow.
Calling `read()` fails twice. The method lacks `file` and can only read
`buffer`. Declaring the `Fs` effect would leave both errors in place.

## Calls

These calls use a mutable binding. Both also work on a `Progress`
remainder because the operation never needs `file`.

```text
state.scanLine()
scanLine(&mut state)
```

In the free function call, `&mut` tells the reader that the call can
mutate the argument. The parameter lists the actual borrows. The compiler
must borrow those fields directly. Creating a whole-state mutable
reference first would conflict with any live reference into the buffer.

This distinction matters when extracting an argument into a variable.

```text
let line = &state.buffer
scanLine(&mut state)
inspect(line)
```

Accept this direct call. Replacing the middle line with
`let all = &mut state` followed by `scanLine(all)` would fail at the
binding. It asks for the whole state while `line` is live. A reader must
look up the parameter to understand why the direct call works.

## Alternative

We considered repeating the field list at the call site. The reader
can then see every borrow locally. Changing the required fields means
editing every call.

```text
scanLine(state only { &pattern, &buffer, &mut count })
```

We chose the concise calls above. The compiler can pass three separate
arguments to a helper.

```text
scanLine(&state.pattern, &state.buffer, &mut state.count)
```

## Checks for the prototype

I tested the three separate arguments with Rust 1.96.1. The input was
`bark`, the pattern was `ark` and the file field was a byte standing in
for a handle. Each test used the held reference again after the call.

| Held across the call | Rust result | Reason |
| --- | --- | --- |
| `&state.pattern` | Count became 1 | Both uses read the pattern. |
| `&state.buffer` | Count became 1 | Both uses read the buffer. |
| `&mut state.file` | Count became 1 | The helper never borrows the file. |
| `&state.count` | E0502 | The helper needs exclusive access. |
| `&mut state.buffer` | E0502 | The helper needs to read the buffer. |
| `&mut state.count` | E0499 | Two exclusive borrows overlap. |

Run these cases against the method and the free function. The Rust test checks
the separate borrows. It cannot validate Alunan's call syntax.
Also reject a write to `pattern` in the body and a call on a remainder
missing `buffer`.

[ADR 0024](0024-permission-aliases.md) defines how to name these field
lists and tie a returned borrow to one field.

## Checked calls

Search [the scanner](../../tests/programs/mixed-fields.alu) for
`&mut count`. Both calls can write the count while the caller keeps
a copy of the buffer view. Replacing the pattern byte before printing
works because the return source is `state.buffer`. Replacing a byte
of that buffer fails. The guard on the increment proves the sum fits.

[The forwarding example](../../tests/programs/mixed-forward.alu)
passes different fields of a remainder to one helper. A callback
and an effect handler both change the original fields. The compiler
checks the field's declared bound at every assignment. At a call,
it forgets earlier values of fields the callee can change. Keeping
those facts would let [this method](../../tests/programs/mixed-stale.alu)
move an index past the end of the input after the caller checked it.

Run `cargo test --locked mixed_field_borrows`. The [held references](../../tests/programs/held-fields.alu)
cover the six cases above for methods and free functions. Use `line.*`
to read a field through its reference and `file.* = b'z'` to write a
scalar. Borrowing [the whole record](../../tests/programs/held-whole.alu)
first fails at the binding. The diagnostic points to the earlier borrow
and the later read. The compiler emits the same C for this example with
each named reference replaced by direct field access.

Field assignments currently accept scalar values. The checker handles
named references to scalar and borrowed view fields within one function.
Passing the individual references across calls remains open.

## Views of owned fields

In [the field storage example](../../tests/programs/field-storage.alu),
`show` receives the entire owner. The `mut` on its parameter lets it
update `count`. Follow `state.line()` to `from self.data` and
`state.name()` to `from self.label`. Neither view borrows the count.
After both prints, `move state` can transfer the two owners for cleanup.

The direct spelling is `state.data.bytes()`. Given a reference
`let saved = &state.data`, write `saved.*.bytes()`. Reading
`saved.*` alone would copy an owner. The interpreter keeps the
original record slot, field and byte range across calls. Native
code reads the embedded buffer header. Neither path allocates a
second copy of the data.

Run `cargo test --locked field_storage` for 120 combinations of
receivers, views, conflicting accesses and last uses. The [early
split](../../tests/programs/field-storage-stale.alu) fails at the move.
Changing `update` to take `&mut data` also fails, even if its body
still changes only the count. The tests inject failures into both
allocations and both writes. The [field writes example](../../tests/programs/field-writes.alu)
allows `state.rename()` while the caller still reads `state.data`.
Search for `&mut label` to see which field the method can change.
It clears the string and writes five bytes into the same allocation.
Calling `state.replace()` there would invalidate the view.

Run `cargo test --locked field_writes`. The example requests four bytes
for the buffer and five for the string. Neither method makes a request.
The final split transfers both owners to explicit releases.
