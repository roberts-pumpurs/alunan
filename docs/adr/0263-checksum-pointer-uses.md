# 0263. Check how the extracted checksum uses the loan

Accepted for the reviewed checksum on arm64 macOS.

## Question

Could the generated entry pass `data` to a second function and still
return the right checksum? A call to an empty Rust helper does exactly
that. It adds no static for the [global check](0204-checksum-reuse.md)
to find and needs no external function.

```sh
rg -n 'from_raw_parts|invoke_' src/adr_0091_cargo_integration/bridge.rs
rg -n 'as digest|fn hash|bytes.len|bytes\[i\]' examples/rust-checksum/checksums/src/lib.rs
rg -n 'global_decls|check_loans|loan_paths|forward|redirect|as_ptr' tests/rust-proof.py
rg -n 'bridge_spec|hash_spec|allBytes' verification/rust
(cd examples/rust-checksum && ../../target/debug/alunan explain --host --locked --bin reviewed)
```

Open the generated Rust sources listed by `explain`. Follow the nonempty
branch in `lib.rs` to `invoke_0` in `alunan_adapter_0/lib.rs`.
The adapter calls `digest`, which the crate exports as an alias for
`byte_sum::sum::hash`. The [runner](../../tests/rust-proof.py) resolves
the function IDs in Charon's output. A search for `hash` alone also
finds the test helper with the same name.

## Decision

Check the structured bodies in the same fresh Charon file that Aeneas
translates. Ask Charon to write names and types inline. Start at the
first argument of each function and require the following uses.

* The entry copies the pointer into the first argument of
  `core::slice::raw::from_raw_parts`. It lends the resulting slice to
  `alunan_adapter_0::invoke_0` and gets a `u32`.
* The adapter lends its slice to `byte_sum::sum::hash` and gets a `u32`.
* The loop in `hash` borrows the slice for its length and for indexing.
  The slice is the second argument of the extracted index operation.
  The loop copies a `u8` through the returned reference.

Count every occurrence of each local place, including those in projections,
branches and unwind blocks. Discount direct local destinations and the
borrow checker's fake reads. A shared slice borrow must take its data and
length from the same local. Follow each copy, borrow and direct call
through temporaries until it produces a scalar. Check the callee and
argument position at each call. Reject any other use of a tracked local.

The check ignores temporary names and numbers. It can reject a harmless
extra copy or a different lowering of the same loop. To review a change,
compare the paths in `check_loans` with the operations in Charon's
`fun_decls`.

## Check

Run the [pinned proof](../../examples/rust-checksum/README.md#check-the-proof).
The runner extracts four changes separately. Each passes the global check
and must fail the new check in the changed function.

* Pass `data` to an empty helper before the length assertion.
* Cast `data` to `usize` and discard the address.
* Redirect the adapter call through a local `hash` that returns the same
  sum by calling `digest`.
* Recover the pointer with `bytes.as_ptr()` inside the checksum.

The runner never executes these variants. Saving the pointer in a static
still fails the global check. The length and arithmetic changes still
reach Lean. The logging change still reaches the external function check.

## Trust

The [Rust composition](0100_formal_verification/0113-rust.md) gains a
syntactic check on the three extracted bodies. It combines uses across
branches and does not count dynamic calls. Lean checks the empty case,
loan length and result. Trust Charon's coverage and types,
the pinned core operations and Aeneas's library models. The runner groups
core implementation blocks by module and method name.

The [compiled caller](0236-checksum-byte-arguments.md) still assumes
synchronous return, no native retention and no competing writes. The
check cannot establish pointer provenance or connect a Lean token to a
machine address. It covers neither hidden effects in trusted code nor
changes introduced by compilation, the ABI or linking.
