# 0194. Check the slice selected by the Alunan checksum caller

Accepted for the [reviewed checksum](0183-rust-checksum-proof.md).

## Question

If the caller passes a prefix instead of the requested interior bytes,
can the Rust proof still pass? Can a rejected range reach Rust?

```sh
rg -n 'fn window|checksum\(' examples/rust-checksum/src/bin/reviewed.alu
rg -n 'WindowGraph|WrongWindow|window_graph' tests/rust-proof.py
rg -n 'theorem call|from_heap|assumed' verification/rust/Window.lean.in
(cd examples/rust-checksum && ../../target/debug/alunan dump-lean --locked \
    --bin reviewed --item window --assume rust::checksums::digest)
```

Look up the slice instruction in the last block of `window`. Follow
the call to `checksum` and then the assumed entry. Compare the bytes
in the event with the region of the [allocation](0187-checksum-loan.md)
used by the generated Rust bridge.

## Decision

Check the [caller](../../verification/rust/Window.lean.in) for all
valid byte inputs, two 64-bit endpoints and any u32 reply. A reversed
range or an end past the length returns zero with no foreign event.
An empty range in bounds makes one call with empty bytes. Both can
produce zero, so a return value alone cannot tell them apart.

Run the actual exported graph through both guards, the [slice](0191-local-byte-arrays.md),
the helper and both returns. Import the original checksum and window
graphs in the same proof by changing only the second export's namespace.
Use the same generated entry name in both event claims.

For a live block, start at the loan offset and end at offset plus
count. Prove that the selected bytes equal the region in the Rust
proof. Use the translated bridge result to discharge the assumed
reply. The theorem still requires the native pointer to designate that
live, stable allocation and the length to fit in isize.

## Check

Run the [pinned extraction](../../examples/rust-checksum/README.md#check-the-proof).
Audit `Window.call` and `Window.from_heap`. Change only the start
of the Alunan slice to zero. The program still checks. The proof
must fail on the bytes in the event. Run the reviewed executable
on macOS and both Linux architectures for an interior, empty,
reversed and oversized range.
