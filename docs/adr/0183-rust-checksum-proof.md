# 0183. Check the Rust checksum at the Alunan call

Accepted for the reviewed checksum on arm64 macOS.

## Question

If the bridge lends Rust one byte too few, which theorem fails? What
if the Alunan caller passes an empty slice in place of its input?

```sh
rg -n 'checksum|digest' examples/rust-checksum/src/bin/reviewed.alu
rg -n 'rust_target|native.symbol' src/adr_0102_lean/calls.rs
rg -n 'from_raw_parts|invoke_|const _: fn' src/adr_0091_cargo_integration/bridge.rs
rg -n 'hash_spec|bridge_spec|supplies_answer|loan' verification/rust
rg -n 'length|arithmetic|logging|Wrong.lean' tests/rust-proof.py
```

[Export the caller](../../examples/rust-checksum/README.md#check-the-proof).
The assumed function name in its event encodes the native symbol.
Compare that symbol with the C call in `dump-c` and the Rust entry in
the generated sources listed by `explain --host`. The package alias
alone would miss a different target, specialization or compiled unit.

## Decision

Require `--assume rust::checksums::digest` for Lean export of the
[reviewed call](../../examples/rust-checksum/src/bin/reviewed.alu).
Limit this boundary to admitted functions taking a shared byte slice
and returning u32. The export retains the assumed answer. It grants no
effects and does not change [review](0090_rust_support/0090-foreign-interfaces.md).
The theorem below uses one fixed answer and checks one call per
invocation. [Ordered calls](0211-checksum-answers.md) let one boundary
return different results within an invocation.

The [runner](../../tests/rust-proof.py) starts in a fresh copy. It
compares the generated Cargo lock with the Alunan lock, checks the
selected feature and profile, and records the target cfg and hashes
of the source inputs. It uses the generated sources with the locked
Cargo workspace, static library output, release profile, thin LTO
and abort on panic. Charon starts at the exported C entry and includes
the adapter and the actual checksum. A fresh Cargo target directory for
each extraction prevents a previous native build from skipping Charon.
Aeneas translates this graph into one Lean project.

The Rust implementation indexes the slice explicitly. The previous
iterator fold required an opaque external definition. For calls without
a named lifetime, check the exact function pointer type in a constant
and call the function directly. This keeps the type check and avoids an
indirect call that Aeneas could not translate. Slice reconstruction
asserts the isize bound. The core panic handler aborts on failure.
The proof discharges this assertion for valid lengths.

## What Lean checks

* [The checksum](../../verification/rust/Checksum.lean) terminates and
  returns the sum of the unsigned byte values modulo 2^32. The remaining
  length decreases. The index cannot wrap even though the release build
  uses wrapping arithmetic. The accumulator can wrap.
* [The bridge](../../verification/rust/Bridge.lean.in) returns that
  value for the same bytes. With length zero the bridge does not read
  the pointer. Otherwise the proof takes a premise about the exact
  address and length passed to from_raw_parts. Supply the read operation
  as a [parameter](../../verification/rust/FunsExternal.lean) of the
  generated module. Reject any other external function. Never import
  the template axiom.
* `supplies_answer` uses that result in the exported Alunan program.
  For a valid byte input the machine records exactly one event with
  the selected symbol, original bytes and returned bits, then returns
  the same u32. The runner checks Lean’s transitive axioms against propext,
  Classical.choice and Quot.sound.

## Boundary and checks

Trust the compilers, translation, library models, host ABI and the
test's comparison of the generated C wrapper with its expected call.
The raw read premise requires a live, initialized, contiguous loan in one
allocation, valid for shared reads until return. Byte alignment is one.
The [allocation model](0187-checksum-loan.md) checks the read for a
subrange of one live block. Aeneas does not track native addresses. No claim follows
about arbitrary pointers, stack exhaustion, callbacks, retained pointers
or other threads. This standalone check does not install a package claim.

Run the [pinned proof test](../../examples/rust-checksum/README.md#check-the-proof).
Check a null pointer at length zero, the largest sum before wrap and
one additional byte. Subtract instead of adding and require the checksum
proof to fail. Shorten the Rust loan and require only the bridge proof
to fail. Change the Alunan argument and require failure at the machine
step. Add putchar and reject the new external call. The ordinary package
tests separately reject that change at admission and native linking.
