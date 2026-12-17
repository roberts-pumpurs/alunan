# 0236. Check the compiled checksum caller for every byte

Accepted for the reviewed checksum probe on arm64 macOS.

## Question

Would `incrementSum(7u8)` still return true if the compiled function
stored 255 in the first byte?

```sh
rg -n 'incrementSum|bytes\[0\] = a|before <' examples/rust-checksum/src/bin/reviewed.alu
rg -n 'probe.c|@increment|def decode|constantInput' tests/rust-proof.py
rg -n 'loans|calls|Ordered|allBytes|probeRejected|increases|fresh' verification/rust
```

Yes. Rust would return 255 and 256. The expected answers are 7 and 8.
Both comparisons succeed. The [reviewed command](0220-native-checksum-caller.md)
only passes 255, so Clang removes the parameter. To check a different
input, follow the parameter in the optimized body printed by the
[runner](../../tests/rust-proof.py).

## Decision

Keep the command check. Compile the same complete `dump-c` output
again with a probe that exports a constant function pointer to
`incrementSum`. Rename the generated `main` for this build. A separate
C driver calls the pointer with each byte in order. Taking the address
keeps one function with an `i8` parameter. The runner checks the pointer
target, signature and every instruction of that function.

[Native.loans](../../verification/rust/Native.lean.in) checks that the
function clears one live two-byte slot and stores its parameter at the
base. The specialized command initializes both bytes with one 16-bit store.
`Native.calls` checks the rest of both bodies. The two calls lend the
same slot to the extracted Rust entry. The store between calls changes
the byte at offset one. The caller returns the unsigned comparison of
the two answers in call order.

For every `a : U8`, `Native.allBytes` identifies the snapshots as
`[a, 0]` and `[a, 1]`. [Increment.increases](../../verification/rust/Increment.lean.in)
uses successive grants for one token to prove that the Aeneas entry
returns `a` and `a + 1` as 32-bit sums. The exported machine replays
those arguments and answers in order and returns true. At 255 the
snapshots also match the specialized body, as `Native.ordered` checks.

## Check

Run the [pinned proof](../../examples/rust-checksum/README.md#check-the-proof)
with Apple Clang 21.0.0, build `clang-2100.4.1.1`, C11 and `-O2`.
The runner links the decoded LLVM module with the release Rust archive
and checks 256 results. Five changes still return true for every input.

- Store 255 in place of the parameter.
- Read the second slice from a string whose first two bytes sum to 256.
- Omit the zero from the first loan.
- Store 2 at offset one.
- Compare the first answer with 257.

Storing zero again returns false for every input. The runner also moves
the lifetime end before the second call in the proof input alone.
`Native.probeRejected` checks all seven changes for every byte.

## Trust

The [original assumptions](0220-native-checksum-caller.md#trust) still
apply. Trust the source label, the driver, the LLVM decoder and its
interpretation of valid instructions, the ABI, the final compilation
and the link. Lean checks the decoded fragment. It assumes synchronous
loans with no retention or competing writes. The link between a loan token and
a machine address remains an assumption. The proof covers this probe
build. Other Clang lowerings can require a different decoder.
