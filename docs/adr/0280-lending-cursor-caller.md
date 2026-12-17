# 0280. Check the original lending cursor caller

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).
This replaces the [manual caller check](0276-lending-cursor-reborrow.md#the-caller).

## Question

Which byte does `main` read after `pause()`? Can it pull another pair
before that read?

```sh
file=tests/programs/lending-cursor.alu
rg -n 'fn main|first|tail|pause|second' "$file"
target/debug/alunan dump-lean --machine --item main "$file"
rg -n 'arguments|\.len x|\.index x|def Program.entry' verification/Alunan.lean
```

Follow `first` in the [caller](../../tests/programs/lending-cursor.alu).
It holds `ab`. The slice selects `b`, and the read of `tail[0]` keeps
the loan live through the call. Only then can `pairs.next()` return `bc`.

## Decision

The [exporter](../../src/adr_0102_lean.rs) keeps the `&[Bytes]` parameter
even though this caller never reads it.
The [launcher](0072-program-entry-points.md#arguments-and-services)
still supplies it. Omitting it would change the signature.

The [machine](../../verification/Alunan.lean)
represents the immutable argument list as `.arguments` with one list of
bytes per item. It checks that the count and each length fit the target's
`usize` and that each byte is below 256.

The same `.index` instruction reads an argument or a byte. Look up the
source slot in the function's locals to tell which. Indexing the argument
list returns `Bytes`. Indexing those bytes returns `u8`. A malformed
argument or a graph that treats the list as raw bytes makes `Program.run`
return `none`. An out-of-range index in a well-typed graph gets stuck.

[CallerChecks](../../verification/CallerChecks.lean) finds the destination
of the only slice in `main`. On the only direct call that returns `Unit`,
it reads that slot and the argument list in both the saved frame and
the resumed frame. This avoids fixed instruction numbers. A second
slice would require a new way to identify `tail`.

## Evidence and limits

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py` with Lean 4.36.0 and a C compiler.

The [test](../../tests/lean.py) exports the checked-in `main` unchanged.
The interpreter and native executable returned zero with no extra
arguments and with `"" "ab"`. Lean uses `p` for the program name at
index zero. It also checks an empty list separately. All three proofs
finished within 512 steps and used only `propext`.

Changing only `&first[1..2]` to `&first[0..1]` in a temporary copy
changed the byte in both frames from 98 to 97. Both engines returned
six. Lean rejected all three original claims and accepted the changed
byte and status. The [export test](../../tests/lean.rs) inserts
`discard pairs.next();` after `pause();` in a fresh copy. The loan
checker rejects the early pull before the exporter emits a graph.

In a separate experiment, removing only `pause();` preserved both
status checks. Only `CallerChecks.supplied` failed. It requires the
return edge where `main` gets control back.

The [guarded byte program](../../tests/programs/guarded-byte.alu)
reads the arguments. It indexes the first extra argument by the length
of the second. All three engines returned zero for `ok x`, one for
`x ok`, three for `ok ""` and two with no extra arguments.

The proofs cover these inputs and the exported graph. They leave the
launcher, pointer identity and the loan check itself outside the proof.
The empty `pause` declares `Suspend` and returns immediately.
The [full-pipe test](../../tests/library/task-output.py) exercises
actual native task switches.
