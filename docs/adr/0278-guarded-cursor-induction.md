# 0278. Split on the cursor guard during induction

Accepted for [automatic totality](0100_formal_verification/0103-obligations.md).
This extends [cursor induction](0273-cursor-induction.md) to a literal upper guard.

## Question

Can `scan` finish when the first pull returns 255 and leaves 999,999,999
bytes for the loop? Change both literals in the
[finite scan](../../tests/programs/fallible-finite-cursor.alu).
If only the upper guard changes, the first pull returns 255 only when
one byte remains.

```sh
file=tests/programs/fallible-finite-cursor.alu
rg -n 'self.left|src.next|first ==|zero =' "$file"
rg -n 'upper_guard|guard_steps|cycle|prefix' src/adr_0110_verification/obligations/cursor.rs
dir=$(mktemp -d)
sed 's/left > 2/left > 1000000000/;s/left == 1/left == 999999999/' "$file" > "$dir/Scan.alu"
target/debug/alunan dump-lean --item scan "$dir/Scan.alu"
target/debug/alunan prove-lean --item scan "$dir/Scan.alu"
target/debug/alunan prove-lean --item scan --target wasm32-wasip2 "$dir/Scan.alu"
```

Follow each `.borrow 0` to its call. Use the instruction spans to
distinguish the first call from the loop. In the callee, follow the
false edges of the zero test and the upper guard to `.storeField`.
The equality test reads the field after that store.

## Decision

The [generator](../../src/adr_0110_verification/obligations/cursor.rs)
tries induction before the [finite proof](0271-finite-cursor-scan.md).
At seven, the finite proof allowed 400 steps for each of nine cases,
zero through seven and one case above seven. This fit the generator's
budget of 4,096 steps, but Lean reached its recursion limit. A cutoff
of one billion exceeded the budget for case splitting.

The [induction](../../src/adr_0110_verification/obligations/cursor_induction.lean)
uses the same [pull proof](../../src/adr_0110_verification/obligations/cursor_pull.lean)
at both calls. Zero exhausts the cursor. For `n + 1`, Lean keeps the
comparisons symbolic and splits on their Boolean results. Above the
cutoff the caller propagates the error. Otherwise Lean proves
`1 ≤ n + 1` before subtraction and follows both byte returns. The
number of branches stays fixed when either literal changes.

A successful pull takes 20 steps in the callee, four more than the
unguarded pull. The path into the loop takes 40 steps including the
first pull. A loop iteration takes 33 steps including the next pull.
For each segment, [advances](../../src/adr_0110_verification/obligations/cursor.lean)
checks the empty owner slot during the loan, the restored count against
the callee's final count and the strict decrease on each byte. The
induction hypothesis requires the actual loop frame to contain `n`
and a valid Boolean. The theorem proves a valid return without events
for every count that fits the target word. It leaves the answer unspecified.

## Limits and checks

The generator recognizes equality with a literal and inequality with
zero after the update. Splitting on the comparisons separately makes
Lean check both byte paths even when only one is reachable at a
particular count. Both returns must take the same number of steps.
Other graphs can still use the finite proof within its existing
budget. With a billion as the upper bound, changing the byte test to
`left != 3` leaves the fuel goal open with the input bound and both
call sites.

Run `cargo build --locked` and `python3 -Bu tests/cursor-obligations.py`.
The [test](../../tests/cursor-obligations.py) checks a cutoff of seven
and both variants of the billion limit at 32 and 64 bits. Lean rejects
graphs that read a byte on exhaustion, subtract two with only one byte
left, restore the old count or store one forever.
