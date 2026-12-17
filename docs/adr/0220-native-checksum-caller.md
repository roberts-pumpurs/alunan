# 0220. Check the stack loan in the compiled checksum caller

Accepted for `incrementSum(255u8)` in the reviewed command on arm64 macOS.

## Question

Could the second checksum read the first two bytes of the string in
`main` instead of the local array and still pass the command's checks?

```sh
rg -n 'incrementSum|bytes\[1\]|let bytes' examples/rust-checksum/src/bin/reviewed.alu
rg -n 'dump-c|def native|OPS|otherAllocation' tests/rust-proof.py
rg -n 'loans|ordered|rejected|increases|fresh|from_heap' verification/rust
```

Yes. Both locations contain 255 and 1. The
[ordered calls](0211-checksum-answers.md) record the bytes and result.
Neither identifies the allocation. Follow the pointer operands in
the optimized function printed by the [runner](../../tests/rust-proof.py).

## Decision

Compile the complete `dump-c` output with Apple Clang 21.0.0,
build `clang-2100.4.1.1`, C11 and `-O2`. Clang specializes the caller
to 255 and inlines the C wrapper. Use the source label to locate the
function and check that native `main` calls it. Decode every instruction
in its LLVM body. Reject unsupported instructions.

[Native.loans](../../verification/rust/Native.lean.in) checks one
two-byte stack allocation. The lifetime markers, initial store, both
Rust calls and the address calculation must use its base. The initial
16-bit store of 255 gives bytes 255 and 0 in little-endian order.
After the first call, a store through the address at offset one
changes the second byte to 1. Both calls pass length two to the
extracted entry. The unsigned comparison uses their results in order.
The lifetime ends after the comparison. The caller returns the
comparison result.

`Native.ordered` supplies those two snapshots to the
[loan model](0187-checksum-loan.md) with one token and successive
grants. It applies [Increment.increases](../../verification/rust/Increment.lean.in)
to the translated Rust entry and the exported graph. Rust returns
255 and 256. The comparison and replay both return true for those calls.

## Check

Run the [pinned extraction](../../examples/rust-checksum/README.md#check-the-proof)
with the Clang build above. The runner executes the reviewed command,
then links the decoded LLVM module and its variants with the release
Rust archive. Four changes preserve exit status zero.

- Point the second call at the string with the same bytes.
- Shorten the first loan to one byte, dropping the zero.
- Store 2 instead of 1, so the sum still increases.
- Compare against 257 in place of the second answer.

Storing zero again makes the command exit 8. The runner moves the
lifetime end before the second call only in the proof input.
Executing that read would be invalid.

`Native.rejected` checks all six changes. A different allocation,
length, result operand or lifetime fails the operand checks.
The two changed stores produce different snapshots.

## Trust

The [Rust composition](0100_formal_verification/0113-rust.md) still
trusts the compiler, extraction, library models, graph export and ABI.
Trust the decoder, LLVM's rules for valid single-assignment operands,
stack storage and lifetime, and the final link and machine code.
The check tracks one stack object through the caller. It assumes
the Rust call returns synchronously without retaining or modifying
the bytes and no other actor writes during the loan. The Aeneas token
does not represent a machine address.

The source search finds the caller, but Clang's specialization and
merged stores require reading the optimized body. A different lowering
can require a new decoder. The native check covers this invocation
alone. [ADR 0236](0236-checksum-byte-arguments.md) checks a second
build in which the compiled function takes a byte argument.
