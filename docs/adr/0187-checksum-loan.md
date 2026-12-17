# 0187. Check the checksum loan against one allocation

Accepted for the [extracted checksum bridge](0183-rust-checksum-proof.md).

## Question

If Rust receives a pointer into a block, can the checksum include bytes
from the following block? Which bytes appear in the Alunan call event?

```sh
rg -n 'region|read |from_heap|crosses|released|substituted' verification/rust/Loan.lean.in
rg -n 'from_raw_parts|supplies_answer' verification/rust
rg -n 'window|BRIDGE_SYMBOL|Loan' tests/rust-proof.py
```

Look up the generated symbol in the translated entry and follow
`supplies_answer` into the checked Alunan graph. The native fixture
reads the middle three bytes of a five-byte array. Their sum is 135.

## Decision

Give the translated raw read an immutable
[heap](../../verification/rust/Loan.lean.in) for this call. An allocation
identity maps to either an initialized byte block or no live storage.
Use fresh identities for new allocations. Bind the input token to one
allocation, offset and count. Require the exact token and count. Check
the end of the range in natural numbers against that block alone.

Prove the slice fits and has the requested length. Derive byte and
word bounds for the Alunan argument. Apply the extracted bridge theorem
with this read operation. The result and event refer to the sublist at
the chosen offset. A missing block, a range ending past the block and
a substituted token each make the model read fail. Independently, the
empty branch of the bridge proof needs no read at all.

The pinned Aeneas RawPtr stores a value of the element type. A byte
token can distinguish arguments within this one call. It cannot
encode all native addresses. The caller still has to supply the
correspondence between the token and the actual borrowed region,
including provenance, lifetime, absence of writes and the isize bound.
The proof gives no runtime checks for invalid native pointers.

## Check

Run the [pinned extraction](../../examples/rust-checksum/README.md#check-the-proof).
Audit `Loan.from_heap` and the three rejection theorems. Run the
interior slice and null empty slice through the native entry. Keep
the shortened bridge mutation separate from the allocation checks.
