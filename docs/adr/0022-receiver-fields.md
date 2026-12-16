# 0022. Declare which fields a method borrows

Status: Accepted

## Context

Can grep call `progress.hits()` after extracting the file? Search for
`fn hits` on [`SearchState`](0021-typed-remainders.md), then find the
split that produced `progress`. A signature that says only `&self`
requires the whole receiver even if the body reads a single integer.

## Decision

Allow a method to list the fields it borrows. Keep `&self` and
`&mut self` as requests for the whole receiver. Reject calls to those
methods on a remainder missing any field of the original struct.
Never infer a smaller set from the body. As with [declared effects](0007-explicit-effects.md),
an implementation edit cannot silently change the caller's obligations.

```text
impl SearchState {
    fn hits(self only { &count }) -> Int {
        self.count
    }

    fn read(self only { &mut file, &mut buffer }) -> Result<Int, ReadError> needs Fs
}
```

`SearchState only { count }` describes a value with exactly one field.
`self only { &count }` describes what a method may access. The caller
can keep additional fields. No owned value changes type during the call.

Check two rules independently.

1. **Availability.** The full struct and its derived types can call the
   method if they have every listed field. An unrelated struct with a
   field named `count` gains no methods. The body can use only the listed
   fields, including through other calls.
2. **Borrowing.** A call borrows just those fields. Mark each field with
   `&` for shared access or `&mut` for exclusive access. Check for conflicts with
   [live borrows](0012-ownership.md) of the listed fields.

The first rule lets us reuse a method after a split. The second can help
before any split. For example, take a mutable borrow of the buffer, read
the count and then use the buffer again.

```text
let byte = &mut state.buffer[0]
let n = state.hits()
byte.* = 0
```

`hits` can run here because it only borrows `count`.
Substitute `state.read()?` and the call conflicts with the live borrow
of the buffer. A reader must still follow the last use of `byte`.

## Implementation experiment

Try passing one reference per listed field. For the two methods above,
the compiler could generate the equivalent of these helper calls.

```text
hits(&state.count)
read(&mut state.file, &mut state.buffer)
```

This works even if the count has a different offset in `Progress`.
The caller knows where each field lives. This scheme needs no temporary
struct, field copies or allocation. The cost is an extra argument for
each additional field. Compare this with passing one whole receiver
before choosing a calling convention.

In a Rust 1.96.1 experiment with an eight-byte array, the whole-receiver
call failed with E0502 while the byte was mutably borrowed. Passing
`&state.count` compiled and returned 7. A two-argument helper also
updated the file stand-in and the buffer while a shared borrow of the
count stayed live. This tests the borrow rules in Rust. It gives no
performance measurement for Alunan.

## Alternative and checks

We could require ordinary helpers such as `hits(&progress.count)`.
The call would show each borrowed field directly. The method spelling
saves repetition, but readers have to follow the method signature to
see which fields it borrows.

1. After `let { file, ..progress } = move state`, accept `progress.hits()`.
   Reject `progress.read()` and point to the missing `file` at the split.
2. Add a read of `self.pattern` to `hits`. Reject it at the definition
   even when every caller has a pattern. Repeat through a helper that
   takes the whole state.
3. Hold a mutable borrow of `count` across `hits()`. Reject the call.
   Change the borrowed field to `buffer` and accept it.
4. Change the receiver of `hits` to `&self`. Reject `progress.hits()` even
   though the method body still reads just the count.

[ADR 0023](0023-mixed-field-borrows.md) defines the same field syntax
for mixed permissions and free functions.

## Cost of a shared receiver

Run `python3 docs/research/pilot/record_calls.py` on arm64 macOS.
The [C experiment](../research/pilot/record_calls.py) makes eight million
non-inlined calls on a 40-byte record with two byte views and an index.
One index in four misses. All three builds check the same sum. With Apple
Clang 21 at `-O2`, twelve runs in rotating order gave these medians.

| Argument | CPU time | Executable text |
| --- | ---: | ---: |
| Whole value | 6.054 ms | 452 bytes |
| One shared pointer | 6.092 ms | 436 bytes |
| Two field pointers | 6.026 ms | 448 bytes |

The times are too close to pick a winner. The native compiler passes
one pointer for ordinary `&self`. It avoids copying the record and gave
the smallest code here. Field pointers let a method work across different
layouts. The experiment does not test the Alunan permission checks.

## Checking shared fields

Search [the running example](../../tests/programs/receiver-fields.alu)
for `fn hits` and `..progress`. Both `state.hits()` and `total(&progress)`
can read the count. The latter forwards just the count, so writing to
the backing array of `pattern` before the call is valid. Moving that
write above the last use of `progress.bytes()` fails. An [unavailable field](../../tests/programs/receiver-missing.alu)
fails at the method call even if no caller runs the function.

The caller supplies a pointer to each requested field in declaration
order. Native code groups the pointers in a C struct. The interpreter
uses the original stack slot and the checked field indices. A list
covering the entire original type can use a single shared reference.
No runtime test chooses which fields a method can access.

Run `cargo test --locked receiver_fields`. The tests cover [effect requests](../../tests/programs/receiver-effect.alu)
and [forwarding to a trait helper](../../tests/programs/receiver-trait.alu).
On a concrete value the compiler looks for an inherent method first.
A trait bound selects that trait's method. Bind a constructed value
before calling a method. See [mixed field borrows](0023-mixed-field-borrows.md)
for exclusive permissions. Inherent methods can [forward raises](0050-explicit-propagation.md#method-calls).

## Allocator identity on a receiver

Search [the method example](../../tests/programs/method-growth.alu) for
`impl<S> State<S>`. The caller lends `label` to `rename` after moving
`count` out of the struct. The signature requires `Allocator<S>` for
growth. Passing [another allocator](../../tests/programs/method-growth-wrong.alu)
fails at that argument. The diagnostic also marks the receiver that
fixed `S`. A separate method parameter can name a different allocator
when copying bytes into another owner's storage.

Declare methods that need only a scalar field in `impl State`. A
remainder with just that field carries no allocator identity.
Run `cargo test --locked method_growth` to check the split, both
allocation failures and the two release paths. Renaming `S` leaves
the generated C unchanged. Trait bounds on method type parameters
remain open.
