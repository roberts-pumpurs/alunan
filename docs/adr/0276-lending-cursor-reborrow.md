# 0276. Check both returns from a lending cursor reborrow

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).
This extends the [lending cursor](0272-lending-cursor.md).

## Question

When `nextOrReset` returns `None`, did `Pairs.next` produce a view?
Which offset does the caller get back?

```sh
file=tests/programs/lending-cursor.alu
rg -n 'fn next|self.at|saved|keep|pairs.at' "$file"
target/debug/alunan dump-ir "$file"
target/debug/alunan dump-lean --machine --item nextOrReset "$file"
rg -n 'borrow x|cellOwner|def suspend|def returning' verification/Alunan.lean
```

Follow `saved` in [nextOrReset](../../tests/programs/lending-cursor.alu).
A successful pull advances the cursor before the test of `keep`.
Discarding the view resets the offset and returns a fresh `None`.
Exhaustion resets the offset and moves the original `None` out of `saved`.

## Decision

The [exporter](../../src/adr_0102_lean.rs) emits `.borrow` for a local
cursor or an exclusive parameter of the same cursor type. The
[machine](../../verification/Alunan.lean) accepts a reborrow only from
a parameter. Each call puts the record in the callee's parameter slot.
A temporary reference therefore needs only one slot number in its own
frame. Borrowing another temporary would require following a second
reference and could hide two loans of the same record.

The graph uses the same instruction for both calls. To distinguish them,
look up the source slot in the caller's locals. The [driver](../../verification/lending.alu.in)
lends a `.cursor` to `nextOrReset`, which lends its `.cursorRef` parameter
to `Pairs.next`. Follow `suspend` to see each caller's slot clear.
On each return, `returning` reads the saved call instruction to find
the slot where the updated record belongs.

## Evidence and limits

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py` with Lean 4.36.0 and a C compiler.
The [test](../../tests/lean.py) checks that replacing `main` with the
driver preserves the graph of `nextOrReset`. It checks the replies on
that graph and runs the driver in the interpreter, native code and Lean.

[ResetChecks](../../verification/ResetChecks.lean) reads the reply and
restored record together at each return. Both suspended slots must be
empty when the inner call returns. All three checks finished within 96
steps and used only `propext`. The data stayed `abc` throughout both
returns.

| Start | Keep | Pairs.next reply and offset | nextOrReset reply and offset |
| ---: | --- | --- | --- |
| 1 | true | Some(`bc`) at 2 | Some(`bc`) at 2 |
| 1 | false | Some(`bc`) at 2 | None at 0 |
| 2 | true | None at 2 | None at 0 |

Changing the exhaustion reset to 1 preserved all three replies.
Only `ResetChecks.exhausted` failed. The interpreter and native driver
both exited with status 8. Lean and both drivers agreed again when the
test expected offset 1.

The [export tests](../../tests/lean.rs) check that the loan checker
rejects a second pull while `saved` is live and two exclusive arguments
for the same cursor. A [graph with two simultaneous reborrows](../../verification/Checks.lean)
gets stuck when the second loan finds the parameter slot empty.
The examples check bytes and offsets for these inputs. They leave pointer
identity, lifetime checking, suspension in the original `main` and
compiler correctness outside the proof.

## The caller

Which byte survives the call to `pause`? Search the [original caller](../../tests/programs/lending-cursor.alu)
with `rg -n 'argv|first|tail|pause|second' tests/programs/lending-cursor.alu`.
[ADR 0280](0280-lending-cursor-caller.md) now checks the original
signature. At `997545f` the exporter rejected `&[Bytes]`. To repeat the
earlier manual check, remove only the unused `argv` parameter in a copy.
Export `main` with `dump-lean --machine --item main`. With `Alunan` on
the Lean search path, append this check to the export.

```lean
set_option maxRecDepth 8192 in
theorem answer : Subject.program.run 512 [] = some (.returned (.signed 0) []) := by decide +kernel
#print axioms answer
```

The interpreter and native code both returned zero. Lean checked the
same result within 512 steps using only `propext`. Changing `&first[1..2]`
to `&first[0..1]` selected `a` instead of `b`. Both engines returned six.
Lean rejected zero and accepted six. Inserting `discard pairs.next();`
after `pause();` in the original body failed the loan check at the pull.
This experiment checks a call that returns immediately. The
[full-pipe test](../../tests/library/task-output.py) separately checks
views across actual native task switches.
